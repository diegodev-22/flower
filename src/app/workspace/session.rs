//! Captures reopenable workbench state and applies it at startup.
//!
//! Only paths and layout are saved. A restored tab is a new document loaded
//! from disk, and a visible terminal panel starts a fresh default shell.
//! Saved tab indices are remapped during restoration because a missing file
//! may leave a gap in the saved tab order.

use std::{
    collections::{HashMap, hash_map::Entry},
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

use crate::{
    app::{App, EditorSide, Explorer, Focus, Tab},
    i18n::Message,
    settings::{PanelSession, ProjectSession, SessionFocus, WorkspaceSession, WorkspaceStore},
    ui::MarkdownPreview,
};

impl App {
    /// Restores the project or standalone tabs only for the owning instance.
    pub(in crate::app) fn restore_last_workspace(&mut self) {
        let Some(store) = &self.workspace_store else {
            return;
        };
        if let Some(session) = store.project().or_else(|| store.files())
            && let Err(error) = self.restore_workspace(session)
        {
            self.set_status(Some(Message::error("status-project-restore-error", error)));
        }
    }

    /// Restores a matching project when explicitly requested at startup.
    ///
    /// # Errors
    ///
    /// Returns an error if the project root is no longer available or readable.
    pub(super) fn open_startup_folder(&mut self, path: PathBuf) -> io::Result<()> {
        let session = self
            .workspace_store
            .as_ref()
            .and_then(WorkspaceStore::project)
            .filter(|session| {
                session
                    .project
                    .as_ref()
                    .is_some_and(|project| Path::new(&project.root) == path)
            });
        if let Some(session) = session {
            self.restore_workspace(session)
        } else {
            self.open_folder(path)
        }
    }

    /// Checkpoints the layout and shows a notice if saving starts failing.
    ///
    /// The terminal calls this periodically as well as on clean exit, so
    /// closing the outer terminal does not require the editor's quit command.
    pub(crate) fn checkpoint_workspace(&mut self) {
        if !self
            .workspace_store
            .as_ref()
            .is_some_and(WorkspaceStore::is_primary)
        {
            return;
        }
        let session = self.workspace_session();
        let Some(store) = &mut self.workspace_store else {
            return;
        };
        match store.save(session) {
            Ok(()) => self.workspace_save_failed = false,
            Err(error) if !self.workspace_save_failed => {
                self.workspace_save_failed = true;
                self.set_status(Some(Message::error("status-session-not-saved", error)));
            }
            Err(_) => {}
        }
    }

    /// Captures paths and layout in the order used by the saved tab indices.
    fn workspace_session(&self) -> WorkspaceSession {
        let project = self.explorer.as_ref().map(|explorer| {
            let mut expanded: Vec<_> = explorer.expanded_paths().map(native_path).collect();
            expanded.sort_unstable();
            ProjectSession {
                root: native_path(&explorer.root),
                expanded,
                selected: explorer
                    .selected_entry()
                    .map(|entry| native_path(&entry.path)),
            }
        });
        WorkspaceSession {
            project,
            tabs: self
                .tabs
                .iter()
                .map(|tab| native_path(&tab.document.path))
                .collect(),
            active: self.active,
            split_active: self.split_active,
            editor_split_width: self.editor_split_width,
            previews: self
                .previews
                .each_ref()
                .map(|preview| preview.as_ref().map(|preview| preview.top)),
            focus: match self.focus {
                Focus::Explorer => SessionFocus::Explorer,
                Focus::Editor => SessionFocus::Editor,
                Focus::Terminal => SessionFocus::Terminal,
                Focus::Git => SessionFocus::Git,
            },
            secondary_focused: self.editor_side == EditorSide::Secondary,
            git: PanelSession {
                visible: self.git.visible,
                height: self.git.height,
            },
            git_expanded: self.git.expanded,
            terminal: PanelSession {
                visible: self.consoles.visible,
                height: self.consoles.height,
            },
        }
    }

    /// Restores the surviving tabs and reconnects their saved pane state.
    ///
    /// # Errors
    ///
    /// Returns an error if the saved explorer cannot be opened. Missing or
    /// unreadable individual files are skipped by the tab restore path.
    fn restore_workspace(&mut self, session: WorkspaceSession) -> io::Result<()> {
        self.explorer = session.project.map(restore_explorer).transpose()?;
        let indices = self.restore_tabs(session.tabs);
        let remap = |saved: Option<usize>| saved.and_then(|index| *indices.get(index)?);
        let primary = remap(session.active);
        let secondary = remap(session.split_active);
        self.active = primary
            .or(secondary)
            .or_else(|| (!self.tabs.is_empty()).then_some(0));
        self.split_active = primary.and(secondary);
        self.editor_split_width = self.split_active.and(session.editor_split_width);
        if session.secondary_focused {
            self.focus_editor_side(EditorSide::Secondary);
        }
        // If the primary file disappeared, promote the surviving secondary
        // file with its preview. A fallback tab has no saved preview.
        let preview_rows = match (primary, secondary) {
            (Some(_), Some(_)) => session.previews,
            (Some(_), None) => [session.previews[0], None],
            (None, Some(_)) => [session.previews[1], None],
            (None, None) => [None, None],
        };
        self.previews = [EditorSide::Primary, EditorSide::Secondary].map(|side| {
            let top = preview_rows[side.slot()]?;
            let index = self.editor_tab_index(side)?;
            self.tabs[index].is_markdown().then(|| {
                let mut preview = MarkdownPreview::default();
                preview.top = top;
                preview
            })
        });
        self.git.visible = session.git.visible;
        self.git.height = session.git.height;
        self.git.expanded = session.git_expanded;
        self.consoles.height = session.terminal.height;
        if session.terminal.visible {
            self.launch_console(false, None);
        }
        self.focus = match session.focus {
            SessionFocus::Explorer if self.explorer.is_some() => Focus::Explorer,
            SessionFocus::Terminal if self.consoles.visible => Focus::Terminal,
            SessionFocus::Git if self.git.visible => Focus::Git,
            _ if self.active.is_none() && self.explorer.is_some() => Focus::Explorer,
            _ => Focus::Editor,
        };
        self.refresh_source_control(false);
        Ok(())
    }

    /// Maps original tab indices to surviving tabs, preserving order after gaps.
    fn restore_tabs(&mut self, paths: Vec<OsString>) -> Vec<Option<usize>> {
        let mut opened = HashMap::new();
        paths
            .into_iter()
            .map(|path| {
                let path = PathBuf::from(path);
                if !path.is_absolute() {
                    return None;
                }
                let path = path.canonicalize().ok()?;
                match opened.entry(path.clone()) {
                    Entry::Occupied(entry) => Some(*entry.get()),
                    Entry::Vacant(entry) => {
                        let tab = Tab::open(path).ok()?;
                        let index = self.tabs.len();
                        self.tabs.push(tab);
                        entry.insert(index);
                        Some(index)
                    }
                }
            })
            .collect()
    }
}

fn native_path(path: &Path) -> OsString {
    path.as_os_str().to_owned()
}

fn restore_explorer(project: ProjectSession) -> io::Result<Explorer> {
    let root = Path::new(&project.root).canonicalize()?;
    let expanded = project.expanded.into_iter().map(PathBuf::from).collect();
    let mut explorer = Explorer::open_expanded(root, expanded)?;
    if let Some(path) = project.selected
        && let Some(row) = explorer
            .rows
            .iter()
            .position(|entry| entry.path == Path::new(&path))
    {
        explorer.select(row);
    }
    Ok(explorer)
}
