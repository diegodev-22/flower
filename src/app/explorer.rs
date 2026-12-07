//! Builds a navigable tree without reading directories until they are expanded.
//!
//! The visible rows are a snapshot of the filesystem. Refreshing the snapshot
//! keeps the expanded paths and restores the selection by path when possible.
//! Rendering indexes this flat snapshot; it does not walk the filesystem.
//! Tree indentation and entry widths are measured in terminal cells.

mod project_languages;

use ratatui::layout::Position;

use std::{
    collections::HashSet,
    ffi::OsStr,
    fs, io,
    path::{Component, Path, PathBuf},
};

use crate::{
    editor::{
        SAVE_PREFIX, SAVE_SUFFIX,
        text::{TextBuffer, display_width_from},
    },
    i18n::Message,
};

use super::{App, Focus, Overlay, file_name};

pub(crate) const OPEN_FOLDER_ICON: &str = "🗁 ";
const CLOSED_FOLDER_ICON: &str = "🗀 ";
const TREE_INDENT: usize = 2;

/// The kind of filesystem entry requested from the Explorer toolbar.
#[derive(Clone, Copy)]
pub(crate) enum NewEntryKind {
    File,
    Folder,
}

impl NewEntryKind {
    /// Returns the translation key for the creation dialog title.
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::File => "explorer-new-file",
            Self::Folder => "explorer-new-folder",
        }
    }
}

/// A tree entry captured when its context menu is opened.
#[derive(Clone)]
pub(crate) struct ExplorerTarget {
    pub(crate) path: PathBuf,
    pub(crate) directory: bool,
}

/// Options in the Explorer context menu.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExplorerAction {
    NewFile,
    Rename,
    Delete,
}

impl ExplorerAction {
    /// Lists the commands available for the selected entry type.
    pub(crate) fn items(directory: bool) -> &'static [Self] {
        if directory {
            &[Self::NewFile, Self::Rename, Self::Delete]
        } else {
            &[Self::Rename, Self::Delete]
        }
    }

    /// Returns the menu label's translation key.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::NewFile => "explorer-new-file",
            Self::Rename => "explorer-rename",
            Self::Delete => "explorer-delete",
        }
    }
}

/// The operation that will use the text entered in the Explorer name field.
pub(crate) enum EntryNameAction {
    Create { kind: NewEntryKind, folder: PathBuf },
    Rename(ExplorerTarget),
}

/// A file or directory in the flattened tree, with its indentation level.
pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) depth: usize,
    pub(crate) directory: bool,
    pub(crate) expanded: bool,
}

impl Entry {
    /// Returns one compact vertical guide for each parent folder.
    pub(crate) fn tree_prefix(depth: usize) -> String {
        let mut prefix = String::with_capacity(1 + depth * "│ ".len());
        prefix.push(' ');
        for _ in 0..depth {
            prefix.push_str("│ ");
        }
        prefix
    }

    /// Returns the expansion marker and folder icon, each padded on the right.
    /// Files have no markers, so their names start immediately after the guides.
    pub(crate) fn markers(&self) -> (&'static str, &'static str) {
        Self::markers_for(self.directory, self.expanded)
    }

    /// Provides the same markers for a provisional row that has no disk entry yet.
    pub(crate) fn markers_for(directory: bool, expanded: bool) -> (&'static str, &'static str) {
        match (directory, expanded) {
            (true, true) => ("v ", OPEN_FOLDER_ICON),
            (true, false) => ("> ", CLOSED_FOLDER_ICON),
            (false, _) => ("", ""),
        }
    }

    fn width(&self) -> usize {
        let (chevron, icon) = self.markers();
        let prefix = 1 + self.depth * TREE_INDENT + chevron.len();
        let name_column = prefix + display_width_from(icon, prefix);
        name_column + display_width_from(&file_name(&self.path), name_column)
    }
}

/// Holds the root, persisted expansion choices, and keyboard selection.
pub(crate) struct Explorer {
    pub(crate) root: PathBuf,
    pub(crate) selected: usize,
    pub(crate) top: usize,
    pub(crate) left: usize,
    pub(crate) content_width: usize,
    pub(crate) reveal_selection: bool,
    pub(crate) rows: Vec<Entry>,
    pub(crate) languages: Vec<&'static str>,
    expanded: HashSet<PathBuf>,
    selected_explicitly: bool,
}

impl Explorer {
    /// Creates the tree and verifies that the root can be listed.
    pub(super) fn open(root: PathBuf) -> io::Result<Self> {
        Self::open_expanded(root, HashSet::new())
    }

    /// Reopens the tree with its previously visible expanded directories.
    ///
    /// Only directories reached by the normal tree traversal are expanded.
    ///
    /// # Errors
    ///
    /// Returns an error if the root cannot be listed.
    pub(super) fn open_expanded(root: PathBuf, expanded: HashSet<PathBuf>) -> io::Result<Self> {
        let mut explorer = Self {
            root,
            selected: 0,
            top: 0,
            left: 0,
            content_width: 0,
            reveal_selection: true,
            rows: Vec::new(),
            languages: Vec::new(),
            expanded,
            selected_explicitly: false,
        };
        explorer.refresh()?;
        Ok(explorer)
    }

    /// Returns the directories currently expanded in the tree.
    pub(super) fn expanded_paths(&self) -> impl Iterator<Item = &Path> {
        self.expanded.iter().map(PathBuf::as_path)
    }

    /// Rebuilds the visible tree without following symlinks or junctions.
    pub(super) fn refresh(&mut self) -> io::Result<()> {
        let mut pending = children(&self.root, 0, &self.expanded)?;
        self.languages = project_languages::languages(
            pending
                .iter()
                .filter(|entry| !entry.directory)
                .map(|entry| entry.path.as_path()),
        );
        let mut rows = Vec::new();
        let mut expanded = HashSet::new();
        while let Some(mut entry) = pending.pop() {
            if entry.expanded {
                // A disappearing subfolder should not hide its siblings.
                match children(&entry.path, entry.depth + 1, &self.expanded) {
                    Ok(children) => {
                        expanded.insert(entry.path.clone());
                        pending.extend(children);
                    }
                    Err(_) => entry.expanded = false,
                }
            }
            rows.push(entry);
        }

        let previous_path = self.rows.get(self.selected).map(|entry| &entry.path);
        let selected = previous_path
            .and_then(|path| rows.iter().position(|entry| &entry.path == path))
            .unwrap_or_else(|| self.selected.min(rows.len().saturating_sub(1)));
        self.reveal_selection |= selected != self.selected;
        self.selected = selected;
        self.content_width = rows.iter().map(Entry::width).max().unwrap_or(0);
        self.rows = rows;
        self.expanded = expanded;
        self.top = self.top.min(self.rows.len().saturating_sub(1));
        Ok(())
    }

    /// Clamps the viewport and reveals the selection after keyboard navigation.
    pub(crate) fn prepare_view(&mut self, height: usize) {
        self.top = self.top.min(self.rows.len().saturating_sub(height.max(1)));
        if self.reveal_selection && height > 0 {
            self.top = self.top.min(self.selected);
            if self.selected - self.top >= height {
                self.top = self.selected + 1 - height;
            }
            self.reveal_selection = false;
        }
    }

    pub(super) fn select(&mut self, row: usize) {
        self.selected = row.min(self.rows.len().saturating_sub(1));
        self.selected_explicitly = !self.rows.is_empty();
        self.reveal_selection = true;
    }

    pub(super) fn selected_entry(&self) -> Option<&Entry> {
        self.rows.get(self.selected)
    }

    /// Uses the selected folder or file's parent, falling back to the workspace root.
    fn creation_parent(&self) -> &Path {
        if self.selected_explicitly
            && let Some(entry) = self.selected_entry()
        {
            if entry.directory {
                return &entry.path;
            }
            if let Some(parent) = entry.path.parent() {
                return parent;
            }
        }
        &self.root
    }

    /// Finds the insertion point for a provisional child in the flattened tree.
    ///
    /// Skip descendants when comparing siblings, so the preview appears in the
    /// same folder-first, name-sorted position it will occupy after creation.
    pub(crate) fn creation_row(
        &self,
        folder: &Path,
        directory: bool,
        name: &str,
    ) -> Option<(usize, usize)> {
        let (start, depth) = if folder == self.root {
            (0, 0)
        } else {
            let index = self
                .rows
                .iter()
                .position(|entry| entry.path == folder && entry.expanded)?;
            (index + 1, self.rows[index].depth + 1)
        };
        let new_key = (!directory, name.to_lowercase(), OsStr::new(name));
        let mut index = start;
        while let Some(entry) = self.rows.get(index).filter(|entry| entry.depth >= depth) {
            if entry.depth == depth {
                let name = entry.path.file_name().unwrap_or_default();
                let key = (
                    !entry.directory,
                    name.to_string_lossy().to_lowercase(),
                    name,
                );
                if key >= new_key {
                    break;
                }
            }
            index += 1;
        }
        Some((index, depth))
    }

    /// Creates exactly one child without replacing an existing file or directory.
    fn create_entry(&self, kind: NewEntryKind, parent: &Path, name: &str) -> io::Result<PathBuf> {
        let parent = parent.canonicalize()?;
        if !parent.starts_with(&self.root) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let path = parent.join(name);
        match kind {
            NewEntryKind::File => {
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)?;
            }
            NewEntryKind::Folder => fs::create_dir(&path)?,
        }
        Ok(path)
    }

    /// Verifies that the captured entry is still a regular file or directory in this workspace.
    fn check_target(&self, target: &ExplorerTarget) -> io::Result<()> {
        let path = &target.path;
        let parent = path
            .parent()
            .filter(|parent| parent.starts_with(&self.root));
        let Some(parent) = parent else {
            return Err(io::ErrorKind::PermissionDenied.into());
        };
        if parent.canonicalize()? != parent {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let metadata = fs::symlink_metadata(path)?;
        let kind = metadata.file_type();
        if !(if target.directory {
            kind.is_dir()
        } else {
            kind.is_file()
        }) || is_reparse_point(&metadata)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(())
    }

    fn refresh_and_select(&mut self, path: &Path) -> io::Result<()> {
        self.refresh()?;
        if let Some(row) = self.rows.iter().position(|entry| entry.path == path) {
            self.select(row);
        }
        Ok(())
    }

    /// Opens every parent of a folder and selects that folder in the tree.
    pub(super) fn reveal_folder(&mut self, path: &Path) -> io::Result<()> {
        fs::read_dir(path)?;
        self.expanded.extend(
            path.ancestors()
                .take_while(|folder| *folder != self.root)
                .map(Path::to_path_buf),
        );
        self.left = 0;
        self.refresh_and_select(path)
    }

    /// Updates the selected directory after checking that it can be read.
    pub(super) fn set_expanded(&mut self, expand: bool) -> io::Result<()> {
        let Some(entry) = self.rows.get(self.selected).filter(|entry| entry.directory) else {
            return Ok(());
        };
        if expand {
            fs::read_dir(&entry.path)?;
            self.expanded.insert(entry.path.clone());
        } else {
            self.expanded.remove(&entry.path);
        }
        self.refresh()
    }

    /// Selects the parent of a file or a collapsed directory.
    pub(super) fn select_parent(&mut self) {
        let parent = self.selected_entry().and_then(|entry| entry.path.parent());
        if let Some(index) = self
            .rows
            .iter()
            .position(|row| Some(row.path.as_path()) == parent)
        {
            self.select(index);
        }
    }
}

impl App {
    /// Opens the context menu on a tree row without opening or expanding the entry.
    pub(super) fn explorer_menu(&mut self, offset: usize, anchor: Position) -> bool {
        let Some(explorer) = &mut self.explorer else {
            return false;
        };
        let row = explorer.top + offset;
        let Some(entry) = explorer.rows.get(row) else {
            return false;
        };
        let target = ExplorerTarget {
            path: entry.path.clone(),
            directory: entry.directory,
        };
        explorer.select(row);
        self.dismiss_completion();
        self.selecting_text = false;
        self.scroll_drag = None;
        self.focus = Focus::Explorer;
        self.overlay = Overlay::ExplorerMenu {
            target,
            anchor,
            selected: 0,
        };
        true
    }

    /// Opens the dialog for the menu item on the captured path.
    pub(super) fn choose_explorer_action(&mut self, action: ExplorerAction) {
        let Overlay::ExplorerMenu { target, .. } = &self.overlay else {
            return;
        };
        let target = target.clone();
        self.overlay = match action {
            ExplorerAction::NewFile if target.directory => {
                self.begin_create_entry(NewEntryKind::File, target.path);
                return;
            }
            ExplorerAction::NewFile => return,
            ExplorerAction::Rename => {
                let name = file_name(&target.path).into_owned();
                entry_name_prompt(EntryNameAction::Rename(target), name)
            }
            ExplorerAction::Delete => {
                let dirty = self.tabs.iter().any(|tab| {
                    tab.document.path.starts_with(&target.path) && tab.document.is_dirty()
                });
                Overlay::DeleteEntry {
                    target,
                    dirty,
                    error: None,
                }
            }
        };
    }

    /// Opens a name field with the destination fixed to the current tree selection.
    pub(super) fn prompt_create_entry(&mut self, kind: NewEntryKind) {
        let Some(explorer) = &self.explorer else {
            return;
        };
        self.begin_create_entry(kind, explorer.creation_parent().to_path_buf());
    }

    /// Expands the fixed destination so naming can show a provisional child.
    fn begin_create_entry(&mut self, kind: NewEntryKind, folder: PathBuf) {
        let Some(explorer) = &mut self.explorer else {
            return;
        };
        explorer.left = 0;
        let expand = folder != explorer.root && explorer.expanded.insert(folder.clone());
        let result = if expand { explorer.refresh() } else { Ok(()) };
        self.focus = Focus::Explorer;
        self.overlay = entry_name_prompt(EntryNameAction::Create { kind, folder }, String::new());
        if let Err(error) = result {
            self.entry_name_error("explorer-create-error", error);
        }
    }

    /// Validates the name once for both creation and rename.
    pub(super) fn submit_entry_name(&mut self) {
        let Overlay::EntryName {
            action,
            input,
            error,
            ..
        } = &mut self.overlay
        else {
            return;
        };
        let name = input.as_str();
        if !valid_entry_name(name) {
            *error = Some(Message::new("explorer-invalid-name"));
            return;
        }
        let name = name.to_owned();
        match action {
            EntryNameAction::Create { kind, folder } => {
                let (kind, folder) = (*kind, folder.clone());
                self.create_entry(kind, &folder, &name);
            }
            EntryNameAction::Rename(target) => {
                let target = target.clone();
                self.rename_entry(&target, &name);
            }
        }
    }

    fn create_entry(&mut self, kind: NewEntryKind, folder: &Path, name: &str) {
        let Some(explorer) = &mut self.explorer else {
            return;
        };
        let path = match explorer.create_entry(kind, folder, name) {
            Ok(path) => path,
            Err(reason) => {
                self.entry_name_error("explorer-create-error", reason);
                return;
            }
        };

        // The entry is on disk now; close the prompt even if revealing or opening it fails.
        self.overlay = Overlay::None;
        if let Some(parent) = path.parent().filter(|parent| *parent != explorer.root) {
            explorer.expanded.insert(parent.to_path_buf());
        }
        if let Err(error) = explorer.refresh_and_select(&path) {
            self.set_status(Some(Message::error("status-folder-error", error)));
        }
        if matches!(kind, NewEntryKind::File)
            && let Err(error) = path.canonicalize().and_then(|path| self.open_file(path))
        {
            self.set_status(Some(Message::error("status-file-error", error)));
        }
        self.refresh_source_control(false);
        self.refresh_project_search();
    }

    fn entry_name_error(&mut self, message: &'static str, reason: io::Error) {
        if let Overlay::EntryName { error, .. } = &mut self.overlay {
            *error = Some(if reason.kind() == io::ErrorKind::AlreadyExists {
                Message::new("explorer-name-exists")
            } else {
                Message::error(message, reason)
            });
        }
    }

    /// Renames in place without overwriting and moves open buffers to the new path.
    fn rename_entry(&mut self, target: &ExplorerTarget, name: &str) {
        let Some(explorer) = &mut self.explorer else {
            return;
        };
        let path = target.path.with_file_name(name);
        if path.as_os_str() == target.path.as_os_str() {
            self.overlay = Overlay::None;
            return;
        }
        if let Err(reason) = explorer
            .check_target(target)
            .and_then(|()| renamest::rename_exclusive(&target.path, &path))
        {
            self.entry_name_error("explorer-rename-error", reason);
            return;
        }
        self.overlay = Overlay::None;
        explorer.expanded = explorer
            .expanded
            .drain()
            .map(|folder| relocated_path(&folder, &target.path, &path).unwrap_or(folder))
            .collect();
        let result = explorer.refresh_and_select(&path);
        self.relocate_open_tabs(&target.path, &path);
        if let Err(error) = result {
            self.set_status(Some(Message::error("status-folder-error", error)));
        }
        self.refresh_source_control(true);
        self.checkpoint_workspace();
    }

    /// Sends the confirmed entry to the system trash, then closes affected tabs.
    pub(super) fn submit_delete_entry(&mut self) {
        let Overlay::DeleteEntry { target, error, .. } = &mut self.overlay else {
            return;
        };
        let Some(explorer) = &mut self.explorer else {
            return;
        };
        let removal = explorer
            .check_target(target)
            .map_err(io::Error::other)
            .and_then(|()| trash::delete(&target.path).map_err(io::Error::other));
        if let Err(reason) = removal {
            *error = Some(Message::error("explorer-delete-error", reason));
            return;
        }
        let path = target.path.clone();
        self.overlay = Overlay::None;
        let result = explorer.refresh();
        for index in (0..self.tabs.len()).rev() {
            if self.tabs[index].document.path.starts_with(&path) {
                self.close_tab(index);
            }
        }
        self.focus = Focus::Explorer;
        if let Err(error) = result {
            self.set_status(Some(Message::error("status-folder-error", error)));
        }
        self.refresh_source_control(true);
        self.checkpoint_workspace();
    }

    /// Folds the explorer and Git together without changing either panel's state.
    pub(super) fn set_explorer_collapsed(&mut self, collapsed: bool) {
        if self.explorer_collapsed != collapsed {
            self.explorer_collapsed = collapsed;
            if collapsed && matches!(self.focus, Focus::Explorer | Focus::Git) {
                self.focus = Focus::Editor;
            }
            self.scroll_drag = None;
            self.reveal_editor_cursors();
        }
    }

    /// Toggles the selected folder or opens the selected file in the editor.
    pub(super) fn open_selected(&mut self) {
        let Some(explorer) = &mut self.explorer else {
            return;
        };
        let Some(entry) = explorer.selected_entry() else {
            return;
        };
        if entry.directory {
            if let Err(error) = explorer.set_expanded(!entry.expanded) {
                self.set_status(Some(Message::error("status-folder-error", error)));
            }
        } else {
            let result = entry
                .path
                .canonicalize()
                .and_then(|path| self.open_file(path));
            if let Err(error) = result {
                self.set_status(Some(Message::error("status-file-error", error)));
            }
        }
    }
}

fn entry_name_prompt(action: EntryNameAction, name: String) -> Overlay {
    let mut input = Box::new(TextBuffer::new(name));
    input.select_all();
    Overlay::EntryName {
        action,
        input,
        left: 0,
        error: None,
    }
}

/// Rebases a path inside a renamed entry, preserving its relative suffix.
pub(super) fn relocated_path(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let suffix = path.strip_prefix(from).ok()?;
    Some(if suffix.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(suffix)
    })
}

/// Rejects paths, hidden internal entries, and names the Windows UI cannot reopen.
fn valid_entry_name(name: &str) -> bool {
    if name.trim().is_empty()
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
        || hidden_entry_name(name)
        || !matches!(
            Path::new(name).components().next(),
            Some(Component::Normal(_))
        )
    {
        return false;
    }
    if cfg!(windows) {
        let stem = name
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        let device = matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || matches!(
            stem.strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT")),
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"),
        );
        return !device
            && !name.ends_with(['.', ' '])
            && !name.contains(['<', '>', ':', '"', '|', '?', '*']);
    }
    true
}

pub(super) fn hidden_entry_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(".git")
        || (name.starts_with(SAVE_PREFIX) && name.ends_with(SAVE_SUFFIX))
}

/// Returns siblings in reverse display order for a last-in, first-out traversal.
fn children(root: &Path, depth: usize, expanded: &HashSet<PathBuf>) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(root)? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        if hidden_entry_name(&name_text) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !(kind.is_dir() || kind.is_file())
            || cfg!(windows)
                && entry
                    .metadata()
                    .is_ok_and(|metadata| is_reparse_point(&metadata))
        {
            continue;
        }
        let path = entry.path();
        entries.push(Entry {
            directory: kind.is_dir(),
            expanded: kind.is_dir() && expanded.contains(&path),
            depth,
            path,
        });
    }
    // Directories precede files; names are sorted without case so the tree
    // resembles the ordering of common file explorers on Windows.
    entries.sort_by_cached_key(|entry| {
        let name = entry.path.file_name().unwrap_or_default().to_string_lossy();
        (
            entry.directory,
            std::cmp::Reverse(name.to_lowercase()),
            std::cmp::Reverse(entry.path.clone()),
        )
    });
    Ok(entries)
}

#[cfg(windows)]
pub(super) fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
pub(super) fn is_reparse_point(_: &fs::Metadata) -> bool {
    false
}
