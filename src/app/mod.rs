//! Coordinates the workspace, open tabs, commands, and editor view state.
//!
//! Filesystem operations report recoverable failures through the status bar.
//! Invoking a command through a shortcut, menu, or mouse uses the same code.

mod clipboard;
mod completion;
mod consoles;
mod explorer;
mod general;
mod input;
mod line_markers;
mod menu;
mod project;
mod scroll;
mod source_control;
#[cfg(test)]
#[path = "../../tests/unit/app.rs"]
mod tests;
mod workspace_session;

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use ratatui::layout::Position;

use crate::{
    editor::{
        DiskChange, Document,
        syntax::worker::{SyntaxDocument, SyntaxWorker},
        text::TextBuffer,
        viewport::Viewport,
    },
    i18n::{Language, Message},
    settings::{Preferences, Settings, WorkspaceStore},
    ui::MarkdownPreview,
};
use clipboard::Clipboard;
pub(crate) use consoles::{ConsoleAction, Consoles};
use explorer::Explorer;
pub(crate) use explorer::{Entry, OPEN_FOLDER_ICON};
pub(crate) use general::{General, GeneralField};
pub(crate) use menu::{Menu, MenuItem, ShortcutRow, shortcut_count, shortcuts};
pub(crate) use source_control::{
    CommitComparison, CommitFile, DiffLine, GITHUB_CLI_INSTALL, GitAction, GitDecoration,
    GitDialog, HistoryRow, Repository,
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

/// Selects the editor group whose document receives keyboard and mouse input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EditorSide {
    #[default]
    Primary,
    Secondary,
}

impl EditorSide {
    fn slot(self) -> usize {
        usize::from(self == Self::Secondary)
    }

    fn other(self) -> Self {
        match self {
            Self::Primary => Self::Secondary,
            Self::Secondary => Self::Primary,
        }
    }
}

/// Commands that operate on the workspace or editor tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    OpenFolder,
    OpenFile,
    Save,
    SaveAll,
    MarkdownPreview,
    MarkdownPreviewToSide,
    CloseTab,
    CloseAllTabs,
    Quit,
}

impl Command {
    fn details(self) -> (&'static str, &'static str) {
        match self {
            Self::OpenFolder => ("command-open-folder", "Ctrl+Shift+O"),
            Self::OpenFile => ("command-open-file", "Ctrl+O"),
            Self::Save => ("command-save", "Ctrl+S"),
            Self::SaveAll => ("command-save-all", "Ctrl+Shift+S"),
            Self::MarkdownPreview => ("command-markdown-preview", "F9"),
            Self::MarkdownPreviewToSide => ("command-markdown-preview-side", "Shift+F9"),
            Self::CloseTab => ("command-close-tab", "Ctrl+W"),
            Self::CloseAllTabs => ("command-close-all-tabs", "Ctrl+Shift+F4"),
            Self::Quit => ("command-quit", "Ctrl+Q"),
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
    Editing {
        wrap_lines: bool,
    },
    Shortcuts {
        top: usize,
    },
    OpenPath {
        command: Command,
        input: Box<TextBuffer>,
        left: usize,
        browse_requested: bool,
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

/// Stores a single document and its caches shared by both editor groups.
pub(crate) struct Tab {
    pub(crate) document: Document,
    pub(crate) syntax: SyntaxDocument,
    pub(crate) line_markers: line_markers::DocumentMarkers,
    /// The second viewport is used only when both groups show this document.
    pub(crate) views: [EditorView; 2],
}

impl Tab {
    fn open(path: PathBuf) -> io::Result<Self> {
        Ok(Self {
            document: Document::open(path)?,
            syntax: SyntaxDocument::default(),
            line_markers: line_markers::DocumentMarkers::default(),
            views: Default::default(),
        })
    }

    /// Reports whether the document path is supported by Markdown preview.
    fn is_markdown(&self) -> bool {
        self.document
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                ["md", "markdown", "mdown", "mkd"]
                    .iter()
                    .any(|candidate| extension.eq_ignore_ascii_case(candidate))
            })
    }
}

/// Keeps wrapping geometry and scroll position for one view of a document.
pub(crate) struct EditorView {
    pub(crate) top: usize,
    pub(crate) left: usize,
    pub(crate) reveal_cursor: bool,
    pub(crate) viewport: Viewport,
}

impl Default for EditorView {
    fn default() -> Self {
        Self {
            top: 0,
            left: 0,
            reveal_cursor: true,
            viewport: Viewport::default(),
        }
    }
}

impl EditorView {
    /// Reveals a moved caret without undoing deliberate mouse scrolling.
    pub(crate) fn prepare_view(&mut self, buffer: &TextBuffer, height: usize, width: usize) {
        if !self.reveal_cursor || height == 0 || width == 0 {
            return;
        }
        let (row, column) = buffer.position();
        let (row, column) = self.viewport.caret(row, column);
        self.top = reveal(self.top, row, height);
        self.left = if self.viewport.is_wrapped() {
            0
        } else {
            reveal(self.left, column, width)
        };
        self.reveal_cursor = false;
    }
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
    pub(crate) tabs: Vec<Tab>,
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
    pub(crate) pointer: Option<Position>,
    pub(crate) explorer_width: Option<u16>,
    pub(crate) consoles: Consoles,
    pub(crate) git: source_control::SourceControl,
    syntax_worker: SyntaxWorker,
    marker_job: Option<line_markers::MarkerJob>,
    scroll_drag: Option<scroll::ScrollDrag>,
    selecting_text: bool,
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
            tabs: Vec::new(),
            pending_project: None,
            active: None,
            split_active: None,
            editor_side: EditorSide::Primary,
            editor_split_width: None,
            previews: Default::default(),
            focus: Focus::Editor,
            overlay: Overlay::None,
            status: None,
            pointer: None,
            explorer_width: None,
            consoles: Consoles::default(),
            git: source_control::SourceControl::default(),
            syntax_worker: SyntaxWorker::default(),
            marker_job: None,
            scroll_drag: None,
            selecting_text: false,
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

    fn set_status(&mut self, message: Option<Message>) {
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

    /// Returns the active file's path, or the project root when no file is open.
    pub(crate) fn current_path(&self) -> Option<&Path> {
        self.active_tab()
            .map(|tab| tab.document.path.as_path())
            .or_else(|| {
                self.explorer
                    .as_ref()
                    .map(|explorer| explorer.root.as_path())
            })
    }

    fn choose_menu_item(&mut self, item: MenuItem) {
        match item {
            MenuItem::File(command) => self.command(command),
            MenuItem::General => {
                self.overlay = Overlay::General(General::new(self.settings.preferences));
            }
            MenuItem::Shortcuts => self.overlay = Overlay::Shortcuts { top: 0 },
            MenuItem::Editing => {
                self.overlay = Overlay::Editing {
                    wrap_lines: self.settings.preferences.wrap_lines,
                };
            }
            MenuItem::Terminal(action) => self.console_action(action),
            MenuItem::Git(action) => self.git_action(action),
        }
    }

    /// Applies the preference even if the user config directory is unavailable.
    fn apply_preferences(&mut self, preferences: Preferences) {
        if self.settings.preferences.wrap_lines != preferences.wrap_lines {
            for view in self.tabs.iter_mut().flat_map(|tab| &mut tab.views) {
                view.reveal_cursor = true;
            }
        }
        let message = match self.settings.apply(preferences) {
            Ok(()) => Message::new("status-settings-saved"),
            Err(error) => Message::error("status-settings-not-saved", error),
        };
        self.set_status(Some(message));
        self.overlay = Overlay::None;
    }

    fn apply_editing(&mut self, wrap_lines: bool) {
        self.apply_preferences(Preferences {
            wrap_lines,
            ..self.settings.preferences
        });
    }

    /// Accepts the same paths as the File menu, including non-Unicode paths.
    fn open_startup_path(&mut self, path: &Path) {
        let result = self.resolve(path).and_then(|path| {
            if path.is_dir() {
                self.open_startup_folder(path)
            } else {
                self.open_file(path)
            }
        });
        if let Err(error) = result {
            self.set_status(Some(
                Message::error("status-open-startup-error", error)
                    .with("path", path.display().to_string()),
            ));
        }
    }

    pub(crate) fn active_tab(&self) -> Option<&Tab> {
        self.active_tab_index()
            .and_then(|index| self.tabs.get(index))
    }

    pub(crate) fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.active_tab_index()
            .and_then(|index| self.tabs.get_mut(index))
    }

    pub(crate) fn active_tab_index(&self) -> Option<usize> {
        self.editor_tab_index(self.editor_side)
    }

    pub(crate) fn editor_tab_index(&self, side: EditorSide) -> Option<usize> {
        match side {
            EditorSide::Primary => self.active,
            EditorSide::Secondary => self.split_active,
        }
    }

    /// Reports whether the selected document supports a Markdown preview.
    pub(crate) fn active_is_markdown(&self) -> bool {
        self.active_tab().is_some_and(Tab::is_markdown)
    }

    /// Recognizes the active file's programming language by its path.
    fn active_language(&self) -> Option<crate::lsp::Language> {
        self.active_tab()
            .and_then(|tab| crate::lsp::Language::for_path(&tab.document.path))
    }

    /// Reports whether the active file has an LSP adapter.
    pub(crate) fn editor_is_preview(&self, side: EditorSide) -> bool {
        self.previews[side.slot()].is_some()
    }

    /// Borrows the preview and its source document without duplicating the buffer.
    pub(crate) fn markdown_preview(
        &mut self,
        side: EditorSide,
    ) -> Option<(&mut MarkdownPreview, &TextBuffer)> {
        let index = self.editor_tab_index(side)?;
        Some((
            self.previews[side.slot()].as_mut()?,
            &self.tabs.get(index)?.document.buffer,
        ))
    }

    fn set_editor_tab(&mut self, side: EditorSide, index: usize) {
        self.previews[side.slot()] = None;
        match side {
            EditorSide::Primary => self.active = Some(index),
            EditorSide::Secondary => self.split_active = Some(index),
        }
    }

    fn preview_markdown(&mut self, beside: bool) {
        let side = self.editor_side;
        let Some(index) = self
            .active_tab_index()
            .filter(|_| self.active_is_markdown())
        else {
            self.set_status(Some(Message::new("status-preview-markdown-only")));
            return;
        };
        self.focus = Focus::Editor;
        self.selecting_text = false;
        self.status = None;
        if beside {
            self.previews[side.slot()] = None;
            let other = side.other();
            if self.editor_tab_index(other) != Some(index) || !self.editor_is_preview(other) {
                self.set_editor_tab(other, index);
                self.previews[other.slot()] = Some(MarkdownPreview::default());
            }
        } else {
            let preview = &mut self.previews[side.slot()];
            *preview = preview.is_none().then(MarkdownPreview::default);
        }
    }

    /// Uses a separate wrap cache when the same document is visible at two widths.
    pub(crate) fn editor_view_slot(&self, side: EditorSide) -> usize {
        usize::from(side == EditorSide::Secondary && self.split_active == self.active)
    }

    pub(crate) fn focus_editor_side(&mut self, side: EditorSide) {
        self.editor_side = if self.split_active.is_some() {
            side
        } else {
            EditorSide::Primary
        };
    }

    pub(crate) fn reveal_editor_cursors(&mut self) {
        for side in [EditorSide::Primary, EditorSide::Secondary] {
            if let Some(index) = self.editor_tab_index(side) {
                let slot = self.editor_view_slot(side);
                self.tabs[index].views[slot].reveal_cursor = true;
            }
        }
    }

    /// Applies syntax progress and schedules the next visible file, if needed.
    pub(crate) fn update_syntax(&mut self, allow_edits: bool, terminal_height: u16) -> bool {
        let mut redraw = false;
        if let Some(result) = self.syntax_worker.poll()
            && let Some(tab) = self
                .tabs
                .iter_mut()
                .find(|tab| result.belongs_to(&tab.syntax))
        {
            redraw = tab.syntax.accept(&mut tab.document.buffer, result);
        }
        let focused = self.active_tab_index();
        if let Some(index) = focused {
            self.syntax_worker.prioritize(&self.tabs[index].syntax);
        }
        if !self.syntax_worker.busy() {
            let other = match self.editor_side {
                EditorSide::Primary => self.split_active,
                EditorSide::Secondary => self.active,
            };
            for index in focused
                .into_iter()
                .chain(other.filter(|&index| Some(index) != focused))
            {
                let tab = &mut self.tabs[index];
                if self.syntax_worker.submit(
                    &tab.document.path,
                    &mut tab.document.buffer,
                    &mut tab.syntax,
                    allow_edits,
                    terminal_height,
                ) {
                    if self.syntax_worker.busy() {
                        break;
                    }
                    redraw = true;
                }
            }
        }
        redraw
    }

    /// Reports whether the event loop needs to poll the syntax worker.
    pub(crate) fn syntax_busy(&self) -> bool {
        self.syntax_worker.busy()
    }

    /// Keeps open files and the explorer synchronized with external tools.
    ///
    /// Only the active file is polled. Other tabs are checked on activation
    /// and before saving, so background tabs need no repeated disk reads.
    pub(crate) fn refresh(&mut self) {
        if let Some(explorer) = &mut self.explorer {
            let _ = explorer.refresh();
        }
        self.refresh_active();
        self.refresh_source_control(false);
    }

    fn refresh_active(&mut self) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let already_conflicted = tab.document.disk_conflict;
        match tab.document.refresh() {
            DiskChange::Reloaded => {
                for view in &mut tab.views {
                    view.viewport = Viewport::default();
                    view.reveal_cursor = true;
                }
                tab.syntax = SyntaxDocument::default();
                tab.line_markers = line_markers::DocumentMarkers::default();
                // Reloads start a new buffer at revision zero.
                let index = self.active_tab_index();
                for side in [EditorSide::Primary, EditorSide::Secondary] {
                    if self.editor_tab_index(side) == index
                        && let Some(preview) = &mut self.previews[side.slot()]
                    {
                        preview.invalidate();
                    }
                }
                self.selecting_text = false;
                self.dismiss_completion();
                self.set_status(Some(Message::new("status-reloaded")));
            }
            DiskChange::Conflict if !already_conflicted => {
                self.set_status(Some(Message::new("status-disk-conflict")));
            }
            _ => {}
        }
    }

    /// Selects an existing tab and checks for changes made while it was hidden.
    fn activate(&mut self, index: usize) {
        self.git.close_comparison();
        if self.active_tab_index() != Some(index) {
            self.status = None;
        }
        self.set_editor_tab(self.editor_side, index);
        self.focus = Focus::Editor;
        self.tabs[index].document.buffer.break_typing();
        let slot = self.editor_view_slot(self.editor_side);
        self.tabs[index].views[slot].reveal_cursor = true;
        self.refresh_active();
        self.refresh_source_control(false);
    }

    fn toggle_editor_split(&mut self) {
        if self.split_active.is_some() {
            self.split_active = None;
            self.previews[EditorSide::Secondary.slot()] = None;
            self.editor_side = EditorSide::Primary;
            self.editor_split_width = None;
        } else if let Some(index) = self.active_tab_index() {
            self.set_editor_tab(EditorSide::Secondary, index);
            self.editor_side = EditorSide::Secondary;
        }
        self.focus = Focus::Editor;
    }

    fn command(&mut self, command: Command) {
        self.overlay = Overlay::None;
        match command {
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
        if affected.iter().any(|tab| tab.document.is_dirty()) {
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

    /// Clears every editor group and its documents without refreshing workspace state.
    fn reset_tabs(&mut self) {
        self.dismiss_completion();
        self.git.close_comparison();
        self.tabs.clear();
        self.active = None;
        self.split_active = None;
        self.previews = Default::default();
        self.editor_side = EditorSide::Primary;
        self.editor_split_width = None;
        self.selecting_text = false;
        self.scroll_drag = None;
        self.status = None;
    }

    /// Cancels the current overlay and any project switch waiting for confirmation.
    fn cancel_overlay(&mut self) {
        self.pending_project = None;
        self.overlay = Overlay::None;
    }

    /// Keeps the active document when closing a background tab. If the active
    /// tab closes, selects its right neighbor, or the last remaining tab.
    fn close_tab(&mut self, index: usize) {
        let was_active = self.active_tab_index() == Some(index);
        for side in [EditorSide::Primary, EditorSide::Secondary] {
            if self.editor_tab_index(side) == Some(index) {
                self.previews[side.slot()] = None;
            }
        }
        self.tabs.remove(index);
        let next_index = (!self.tabs.is_empty()).then(|| index.min(self.tabs.len() - 1));
        let adjust = |active: Option<usize>| {
            active.map(|active| {
                if active < index {
                    active
                } else if active == index {
                    next_index.unwrap_or_default()
                } else {
                    active - 1
                }
            })
        };
        self.active = adjust(self.active).filter(|_| !self.tabs.is_empty());
        self.split_active = adjust(self.split_active).filter(|_| !self.tabs.is_empty());
        if self.split_active.is_none() {
            self.editor_side = EditorSide::Primary;
        }
        if was_active {
            if let Some(index) = self.active_tab_index() {
                self.activate(index);
            } else {
                self.clear_active_tab();
            }
        } else {
            self.refresh_source_control(false);
        }
    }

    fn clear_active_tab(&mut self) {
        self.active = None;
        self.split_active = None;
        self.previews = Default::default();
        self.editor_side = EditorSide::Primary;
        self.editor_split_width = None;
        self.status = None;
        self.focus = if self.explorer.is_some() {
            Focus::Explorer
        } else {
            Focus::Editor
        };
        self.refresh_source_control(false);
    }

    /// Resolves relative paths from the open workspace or the launch directory.
    fn resolve(&self, path: &Path) -> io::Result<PathBuf> {
        let base = self
            .explorer
            .as_ref()
            .map_or(self.cwd.as_path(), |explorer| &explorer.root);
        fs::canonicalize(base.join(path))
    }

    fn open_path(&mut self, command: Command, raw: &str) -> bool {
        let raw = raw.trim();
        let path = raw
            .strip_prefix('"')
            .and_then(|text| text.strip_suffix('"'))
            .unwrap_or(raw);
        if path.is_empty() {
            self.set_status(Some(Message::new("status-enter-path")));
            return false;
        }
        self.open_path_value(command, Path::new(path))
    }

    fn open_path_value(&mut self, command: Command, path: &Path) -> bool {
        let result = self.resolve(path).and_then(|path| match command {
            Command::OpenFolder => self.open_folder(path),
            Command::OpenFile => self.open_file(path),
            _ => Ok(()),
        });
        if let Err(error) = result {
            self.set_status(Some(Message::error("status-path-error", error)));
            return false;
        }
        true
    }

    /// Returns the workspace or launch directory for the native path picker.
    pub(crate) fn path_picker_directory(&self) -> &Path {
        self.explorer
            .as_ref()
            .map_or(self.cwd.as_path(), |explorer| &explorer.root)
    }

    /// Completes a native picker request after the terminal has resumed.
    pub(crate) fn take_path_picker_request(&mut self) -> Option<Command> {
        let Overlay::OpenPath {
            command,
            browse_requested,
            ..
        } = &mut self.overlay
        else {
            return None;
        };
        std::mem::take(browse_requested).then_some(*command)
    }

    /// Opens a picker result and preserves its path in the manual-entry dialog on error.
    pub(crate) fn accept_path_picker_selection(&mut self, command: Command, path: PathBuf) {
        if self.open_path_value(command, &path) && matches!(self.overlay, Overlay::OpenPath { .. })
        {
            self.overlay = Overlay::None;
        } else if let Overlay::OpenPath { input, .. } = &mut self.overlay {
            **input = TextBuffer::new(path.to_string_lossy().into_owned());
        }
    }

    /// Opens a different project after confirming before discarding dirty tabs.
    fn open_folder(&mut self, path: PathBuf) -> io::Result<()> {
        if let Some(explorer) = self
            .explorer
            .as_mut()
            .filter(|current| current.root == path)
        {
            explorer.refresh()?;
            self.focus = Focus::Explorer;
            self.status = None;
        } else {
            self.pending_project = Some(Explorer::open(path)?);
            self.request_discard(DiscardAction::SwitchProject);
        }
        Ok(())
    }

    /// Remembers and displays an accepted workspace.
    fn open_workspace(&mut self, explorer: Explorer) {
        self.explorer = Some(explorer);
        self.focus = Focus::Explorer;
        self.status = None;
        self.refresh_source_control(false);
        self.checkpoint_workspace();
    }

    /// Reuses a tab for an already open canonical path to keep edits together.
    fn open_file(&mut self, path: PathBuf) -> io::Result<()> {
        if let Some(index) = self.tabs.iter().position(|tab| tab.document.path == path) {
            self.activate(index);
        } else {
            let tab = Tab::open(path)?;
            self.git.close_comparison();
            self.tabs.push(tab);
            let index = self.tabs.len() - 1;
            self.set_editor_tab(self.editor_side, index);
            self.focus = Focus::Editor;
            self.status = None;
            self.refresh_source_control(false);
        }
        Ok(())
    }

    fn save_active(&mut self) {
        let message = match self.active_tab_mut() {
            None => Message::new("status-no-active-file"),
            Some(tab) if !tab.document.is_dirty() => Message::new("status-no-changes"),
            Some(tab) => match tab.document.save() {
                Ok(()) => Message::new("status-file-saved"),
                Err(error) => Message::error("status-save-error", error),
            },
        };
        self.set_status(Some(message));
    }

    /// Saves independent buffers even if one file has an error or conflict.
    fn save_all(&mut self) {
        let mut saved = 0;
        let mut failed = 0;
        let mut first_failure = String::new();
        for tab in self.tabs.iter_mut().filter(|tab| tab.document.is_dirty()) {
            match tab.document.save() {
                Ok(()) => saved += 1,
                Err(error) => {
                    if failed == 0 {
                        first_failure = format!("{}: {error}", file_name(&tab.document.path));
                    }
                    failed += 1;
                }
            }
        }
        self.set_status(Some(if failed > 0 {
            Message::new("status-save-all-error")
                .with("saved", saved)
                .with("failed", failed)
                .with("detail", first_failure)
        } else if saved > 0 {
            Message::new("status-save-all").with("saved", saved)
        } else {
            Message::new("status-no-changes")
        }));
    }
}

/// Supplies a friendly display name, including for filesystem roots.
pub(crate) fn file_name(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
}
