//! Owns the workbench state and dispatches commands to their feature modules.
//!
//! Filesystem operations report recoverable failures through the status bar.
//! Invoking a command through a shortcut, menu, or mouse uses the same code.
//! Modal state and workbench focus determine where an input event goes; the
//! renderer reports geometry but does not select or execute commands.

mod clipboard;
mod completion;
mod consoles;
mod document_find;
mod editor_tabs;
mod explorer;
mod general;
mod images;
mod input;
mod line_markers;
mod menu;
mod panel_visibility;
mod run;
mod scroll;
mod search;
mod shortcut_editor;
mod source_control;
#[cfg(test)]
#[path = "../../tests/unit/app/mod.rs"]
mod tests;
mod workspace;

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use ratatui::layout::Position;

use crate::{
    editor::{syntax::worker::SyntaxWorker, text::TextBuffer},
    i18n::{Language, Message},
    settings::{Settings, WorkspaceStore},
    ui::MarkdownPreview,
};
use clipboard::Clipboard;
pub(crate) use consoles::{ConsoleAction, Consoles};
pub(crate) use document_find::{DocumentFind, FindAction};
pub(crate) use editor_tabs::{EditorSide, Tab};
use explorer::Explorer;
pub(crate) use explorer::{
    Entry, EntryNameAction, ExplorerAction, ExplorerTarget, NewEntryKind, OPEN_FOLDER_ICON,
};
pub(crate) use general::{Editing, General, GeneralField};
#[cfg(windows)]
pub(crate) use general::{TransparencyDraft, TransparencyUpdate};
pub(crate) use images::{ImageState, ImageTab};
pub(crate) use menu::{Menu, MenuItem};
pub(crate) use search::{ProjectSearch, SearchAction, SearchMode};
pub(crate) use shortcut_editor::{ShortcutEditor, shortcut_count, shortcut_title};
pub(crate) use source_control::{
    BRANCH_MENU_ACTIONS, BranchTarget, CommitFile, ComparisonSource, DiffLine, GITHUB_CLI_INSTALL,
    GitAction, GitComparison, GitDecoration, GitDialog, GithubSetupAction, HISTORY_GRAPH_COLUMNS,
    HistoryRow, Repository, SourceControl, github_login_command,
};

const STATUS_DURATION: Duration = Duration::from_secs(5);

/// A temporary notice in the workbench footer.
struct StatusNotice {
    message: Message,
    deadline: Instant,
}

/// Controls which pane receives unmodified keys and shows a focused border.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Focus {
    Explorer,
    Editor,
    Terminal,
    Git,
}

/// Commands that operate on the workspace or editor tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    OpenFolder,
    OpenFile,
    SearchPaths,
    SearchText,
    FindInDocument,
    Save,
    SaveAll,
    MarkdownPreview,
    MarkdownPreviewToSide,
    CloseTab,
    CloseAllTabs,
    Quit,
}

impl Command {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::OpenFolder => "command-open-folder",
            Self::OpenFile => "command-open-file",
            Self::SearchPaths => "command-search-paths",
            Self::SearchText => "command-search-text",
            Self::FindInDocument => "command-find-in-document",
            Self::Save => "command-save",
            Self::SaveAll => "command-save-all",
            Self::MarkdownPreview => "command-markdown-preview",
            Self::MarkdownPreviewToSide => "command-markdown-preview-side",
            Self::CloseTab => "command-close-tab",
            Self::CloseAllTabs => "command-close-all-tabs",
            Self::Quit => "command-quit",
        }
    }
}

/// Owns any input that temporarily takes precedence over the editor.
pub(crate) enum Overlay {
    None,
    Menu {
        menu: Menu,
        selected: usize,
    },
    General(General),
    Editing(Editing),
    Shortcuts(ShortcutEditor),
    Find(Box<DocumentFind>),
    OpenPath {
        command: Command,
        input: Box<TextBuffer>,
        left: usize,
        browse_requested: bool,
    },
    ExplorerMenu {
        target: ExplorerTarget,
        anchor: Position,
        selected: usize,
    },
    EntryName {
        action: EntryNameAction,
        input: Box<TextBuffer>,
        left: usize,
        error: Option<Message>,
    },
    DeleteEntry {
        target: ExplorerTarget,
        dirty: bool,
        error: Option<Message>,
    },
    ConfirmDiscard(DiscardAction),
    Git(Box<GitDialog>),
}

/// The operation pending confirmation when it would discard unsaved edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiscardAction {
    Quit,
    CloseTab(usize),
    CloseAllTabs,
    SwitchProject,
}

/// Returns the origin that keeps an index inside a viewport of nonzero size.
pub(crate) fn reveal(origin: usize, index: usize, extent: usize) -> usize {
    index
        .saturating_add(1)
        .saturating_sub(extent)
        .max(origin.min(index))
}

/// Owns the state shared by input handlers and rendering.
pub(crate) struct App {
    cwd: PathBuf,
    clipboard: Clipboard,
    completion: completion::Completion,
    pub(crate) settings: Settings,
    workspace_save_failed: bool,
    pub(crate) explorer: Option<Explorer>,
    pub(crate) search: ProjectSearch,
    last_find_query: String,
    pub(crate) tabs: Vec<Tab>,
    image_job: Option<images::ImageJob>,
    pending_project: Option<Explorer>,
    /// Active tab in the primary editor group.
    pub(crate) active: Option<usize>,
    /// Active tab in the optional secondary editor group.
    pub(crate) split_active: Option<usize>,
    /// Editor group that currently receives input.
    pub(crate) editor_side: EditorSide,
    /// Requested width of the primary editor view while split.
    pub(crate) editor_split_width: Option<u16>,
    previews: [Option<MarkdownPreview>; 2],
    pub(crate) focus: Focus,
    pub(crate) overlay: Overlay,
    status: Option<StatusNotice>,
    panel_visibility: panel_visibility::PanelVisibility,
    pub(crate) pointer: Option<Position>,
    pointer_hover: bool,
    pub(crate) explorer_width: Option<u16>,
    pub(crate) consoles: Consoles,
    last_run: Option<run::Request>,
    pub(crate) git: SourceControl,
    syntax_worker: SyntaxWorker,
    marker_job: Option<line_markers::MarkerJob>,
    scroll_drag: Option<scroll::ScrollDrag>,
    console_mouse_capture: Option<usize>,
    selecting_text: bool,
    #[cfg(windows)]
    pub(crate) terminal_transparency_request: Option<TransparencyUpdate>,
    pub(crate) should_exit: bool,
    // Keep the presence lock until the rest of the workbench has shut down.
    workspace_store: Option<WorkspaceStore>,
}

impl App {
    fn new(cwd: PathBuf) -> Self {
        Self {
            cwd,
            clipboard: Clipboard::default(),
            completion: completion::Completion::default(),
            settings: Settings::default(),
            workspace_save_failed: false,
            explorer: None,
            search: ProjectSearch::default(),
            last_find_query: String::new(),
            tabs: Vec::new(),
            image_job: None,
            pending_project: None,
            active: None,
            split_active: None,
            editor_side: EditorSide::Primary,
            editor_split_width: None,
            previews: Default::default(),
            focus: Focus::Editor,
            overlay: Overlay::None,
            status: None,
            panel_visibility: panel_visibility::PanelVisibility::new(false, false, Instant::now()),
            pointer: None,
            pointer_hover: false,
            explorer_width: None,
            consoles: Consoles::default(),
            last_run: None,
            git: source_control::SourceControl::default(),
            syntax_worker: SyntaxWorker::default(),
            marker_job: None,
            scroll_drag: None,
            console_mouse_capture: None,
            selecting_text: false,
            #[cfg(windows)]
            terminal_transparency_request: None,
            should_exit: false,
            workspace_store: None,
        }
    }

    /// Opens the requested path or restores the remembered workbench when alone.
    pub(crate) fn start(cwd: PathBuf, settings: Settings, path: Option<&Path>) -> Self {
        let mut app = Self::new(cwd);
        app.explorer_width = settings.explorer_width;
        let store = settings.workspace_store();
        app.settings = settings;
        app.panel_visibility = panel_visibility::PanelVisibility::new(
            app.settings.preferences.hide_explorer,
            app.settings.preferences.auto_hide_menu,
            Instant::now(),
        );
        let registration_error = match store {
            Ok(store) => {
                app.workspace_store = store;
                None
            }
            Err(error) => Some(error),
        };
        if let Some(path) = path {
            app.open_startup_path(path);
        } else {
            app.restore_last_workspace();
        }
        if let Some(error) = registration_error
            && app.status.is_none()
        {
            app.set_status(Some(Message::error("status-session-unavailable", error)));
        }
        app
    }

    pub(crate) fn language(&self) -> Language {
        self.settings.preferences.language
    }

    fn explorer_available(&self) -> bool {
        !self.settings.preferences.hide_explorer || self.search.open
    }

    /// Reports whether the Git panel can receive input, independently of its saved open state.
    fn git_panel_available(&self) -> bool {
        self.git.visible && !self.settings.preferences.hide_explorer
    }

    fn workspace_focus(&self) -> Focus {
        if self.explorer_available() {
            Focus::Explorer
        } else {
            Focus::Editor
        }
    }

    pub(crate) fn set_status(&mut self, message: Option<Message>) {
        self.status = message.map(|message| StatusNotice {
            message,
            deadline: Instant::now() + STATUS_DURATION,
        });
    }

    pub(crate) fn status(&self) -> Option<&Message> {
        self.status.as_ref().map(|notice| &notice.message)
    }

    pub(crate) fn status_deadline(&self) -> Option<Instant> {
        self.status.as_ref().map(|notice| notice.deadline)
    }

    /// Clears an expired footer notice and reports whether to redraw.
    pub(crate) fn expire_status(&mut self, now: Instant) -> bool {
        if self
            .status_deadline()
            .is_some_and(|deadline| now >= deadline)
        {
            self.status = None;
            return true;
        }
        false
    }

    /// Keeps open files and the explorer synchronized with external tools.
    ///
    /// Only the active file is polled. Other tabs are checked on activation
    /// and before saving, so background tabs need no repeated disk reads.
    pub(crate) fn refresh(&mut self) {
        self.sync_preferences(true);
        if let Some(explorer) = &mut self.explorer {
            let _ = explorer.refresh();
        }
        self.refresh_active();
        self.refresh_images();
        self.refresh_source_control(false);
    }

    fn command(&mut self, command: Command) {
        self.overlay = Overlay::None;
        match command {
            Command::SearchPaths => self.open_search(SearchMode::Paths),
            Command::SearchText => self.open_search(SearchMode::Text),
            Command::FindInDocument => self.open_document_find(),
            Command::OpenFolder | Command::OpenFile => {
                self.overlay = Overlay::OpenPath {
                    command,
                    input: Box::new(TextBuffer::new(String::new())),
                    left: 0,
                    browse_requested: false,
                };
            }
            Command::Save | Command::MarkdownPreview | Command::MarkdownPreviewToSide
                if self.git.comparison.is_some() => {}
            Command::Save => self.save_active(),
            Command::SaveAll => self.save_all(),
            Command::MarkdownPreview => self.preview_markdown(false),
            Command::MarkdownPreviewToSide => self.preview_markdown(true),
            Command::CloseTab if self.git.comparison.is_some() => self.git.close_comparison(),
            Command::CloseTab if self.editor_is_preview(self.editor_side) => {
                self.preview_markdown(false);
            }
            Command::CloseTab => {
                if let Some(index) = self.active_tab_index() {
                    self.request_discard(DiscardAction::CloseTab(index));
                }
            }
            Command::CloseAllTabs => self.request_discard(DiscardAction::CloseAllTabs),
            Command::Quit if self.git.busy() => self.set_status(Some(Message::new("git-working"))),
            Command::Quit => self.request_discard(DiscardAction::Quit),
        }
    }

    /// Asks before discarding any dirty buffer targeted by the operation.
    fn request_discard(&mut self, action: DiscardAction) {
        let affected = match action {
            DiscardAction::CloseTab(index) => &self.tabs[index..=index],
            DiscardAction::CloseAllTabs | DiscardAction::Quit | DiscardAction::SwitchProject => {
                &self.tabs
            }
        };
        if affected.iter().any(|tab| tab.is_dirty()) {
            self.overlay = Overlay::ConfirmDiscard(action);
        } else {
            self.discard(action);
        }
    }

    fn discard(&mut self, action: DiscardAction) {
        self.overlay = Overlay::None;
        match action {
            DiscardAction::Quit => self.should_exit = true,
            DiscardAction::CloseTab(index) => self.close_tab(index),
            DiscardAction::CloseAllTabs if !self.tabs.is_empty() => {
                self.reset_tabs();
                self.clear_active_tab();
            }
            DiscardAction::CloseAllTabs => self.git.close_comparison(),
            DiscardAction::SwitchProject => {
                if let Some(explorer) = self.pending_project.take() {
                    self.reset_tabs();
                    self.open_workspace(explorer);
                }
            }
        }
    }

    /// Cancels the current overlay and any project switch waiting for confirmation.
    fn cancel_overlay(&mut self) {
        self.remember_document_find();
        self.pending_project = None;
        self.overlay = Overlay::None;
    }
}

/// Supplies a friendly display name, including for filesystem roots.
pub(crate) fn file_name(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
}
