//! Coordinates the workspace, open tabs, commands, and editor view state.
//!
//! Filesystem operations report recoverable failures through the status bar.
//! Invoking a command through a shortcut, menu, or mouse uses the same code.

mod clipboard;
mod explorer;
mod input;
mod menu;
#[cfg(test)]
#[path = "../../tests/unit/app.rs"]
mod tests;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    editor::{DiskChange, Document, syntax::SyntaxHighlight, text::TextBuffer},
    i18n::{Language, Message},
    settings::Settings,
};
use clipboard::Clipboard;
use explorer::Explorer;
pub(crate) use menu::{Menu, MenuItem, shortcut_count, shortcuts};

/// Controls which pane receives unmodified keys and shows a focused border.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Focus {
    Explorer,
    Editor,
}

/// Commands that operate on the workspace or editor tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    OpenFolder,
    OpenFile,
    Save,
    SaveAll,
    Quit,
}

impl Command {
    fn details(self) -> (&'static str, &'static str) {
        match self {
            Self::OpenFolder => ("command-open-folder", "Ctrl+Shift+O"),
            Self::OpenFile => ("command-open-file", "Ctrl+O"),
            Self::Save => ("command-save", "Ctrl+S"),
            Self::SaveAll => ("command-save-all", "Ctrl+Shift+S"),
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
    General {
        language: Language,
    },
    Shortcuts {
        top: usize,
    },
    OpenPath {
        command: Command,
        input: TextBuffer,
        left: usize,
    },
    ConfirmQuit,
}

/// Stores independent scroll and cursor state for each open document.
pub(crate) struct Tab {
    pub(crate) document: Document,
    pub(crate) syntax: Option<SyntaxHighlight>,
    pub(crate) top: usize,
    pub(crate) left: usize,
    pub(crate) reveal_cursor: bool,
}

impl Tab {
    /// Reveals a moved caret without undoing deliberate mouse scrolling.
    pub(crate) fn prepare_view(&mut self, height: usize, width: usize) {
        if !self.reveal_cursor || height == 0 || width == 0 {
            return;
        }
        let (row, column) = self.document.buffer.position();
        self.top = reveal(self.top, row, height);
        self.left = reveal(self.left, column, width);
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
    pub(crate) settings: Settings,
    pub(crate) explorer: Option<Explorer>,
    pub(crate) tabs: Vec<Tab>,
    pub(crate) active: Option<usize>,
    pub(crate) focus: Focus,
    pub(crate) overlay: Overlay,
    pub(crate) status: Message,
    pub(crate) should_exit: bool,
}

impl App {
    fn new(cwd: PathBuf) -> Self {
        Self {
            cwd,
            clipboard: Clipboard::default(),
            settings: Settings::default(),
            explorer: None,
            tabs: Vec::new(),
            active: None,
            focus: Focus::Editor,
            overlay: Overlay::None,
            status: Message::new("status-start"),
            should_exit: false,
        }
    }

    /// Opens the explicit startup path or restores the last project if omitted.
    pub(crate) fn start(cwd: PathBuf, settings: Settings, path: Option<&Path>) -> Self {
        let mut app = Self::new(cwd);
        app.settings = settings;
        if let Some(path) = path {
            app.open_startup_path(path);
        } else {
            app.restore_project();
        }
        app
    }

    pub(crate) fn language(&self) -> Language {
        self.settings.language
    }

    fn choose_menu_item(&mut self, item: MenuItem) {
        match item {
            MenuItem::File(command) => self.command(command),
            MenuItem::General => {
                self.overlay = Overlay::General {
                    language: self.language(),
                }
            }
            MenuItem::Shortcuts => self.overlay = Overlay::Shortcuts { top: 0 },
        }
    }

    /// Applies the preference even if the user config directory is unavailable.
    fn apply_language(&mut self, language: Language) {
        self.status = match self.settings.set_language(language) {
            Ok(()) => Message::new("status-language-saved"),
            Err(error) => Message::error("status-language-not-saved", error),
        };
        self.overlay = Overlay::None;
    }

    /// Accepts the same paths as the File menu, including non-Unicode paths.
    fn open_startup_path(&mut self, path: &Path) {
        let result = self.resolve(path).and_then(|path| {
            if path.is_dir() {
                self.open_folder(path)
            } else {
                self.open_file(path)
            }
        });
        if let Err(error) = result {
            self.status = Message::error("status-open-startup-error", error)
                .with("path", path.display().to_string());
        }
    }

    /// Attempts to reopen the saved folder without rewriting the saved state.
    fn restore_project(&mut self) {
        let Some(path) = self.settings.last_project() else {
            return;
        };
        match path.canonicalize().and_then(Explorer::open) {
            Ok(explorer) => {
                self.show_workspace(explorer);
                self.status = Message::new("status-project-restored");
            }
            Err(error) => self.status = Message::error("status-project-restore-error", error),
        }
    }

    pub(crate) fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|index| self.tabs.get(index))
    }

    pub(crate) fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.active.and_then(|index| self.tabs.get_mut(index))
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
    }

    fn refresh_active(&mut self) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let already_conflicted = tab.document.disk_conflict;
        match tab.document.refresh() {
            DiskChange::Reloaded => {
                tab.reveal_cursor = true;
                self.status = Message::new("status-reloaded");
            }
            DiskChange::Conflict if !already_conflicted => {
                self.status = Message::new("status-disk-conflict");
            }
            _ => {}
        }
    }

    /// Selects an existing tab and checks for changes made while it was hidden.
    fn activate(&mut self, index: usize) {
        self.active = Some(index);
        self.focus = Focus::Editor;
        self.tabs[index].reveal_cursor = true;
        self.refresh_active();
    }

    fn command(&mut self, command: Command) {
        self.overlay = Overlay::None;
        match command {
            Command::OpenFolder | Command::OpenFile => {
                self.overlay = Overlay::OpenPath {
                    command,
                    input: TextBuffer::new(String::new()),
                    left: 0,
                };
            }
            Command::Save => self.save_active(),
            Command::SaveAll => self.save_all(),
            Command::Quit => {
                if self.tabs.iter().any(|tab| tab.document.is_dirty()) {
                    self.overlay = Overlay::ConfirmQuit;
                } else {
                    self.should_exit = true;
                }
            }
        }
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
            self.status = Message::new("status-enter-path");
            return false;
        }
        let result = self
            .resolve(Path::new(path))
            .and_then(|path| match command {
                Command::OpenFolder => self.open_folder(path),
                Command::OpenFile => self.open_file(path),
                _ => Ok(()),
            });
        if let Err(error) = result {
            self.status = Message::error("status-path-error", error);
            return false;
        }
        true
    }

    /// Replaces the explorer root without closing any open documents.
    fn open_folder(&mut self, path: PathBuf) -> io::Result<()> {
        let explorer = Explorer::open(path)?;
        self.status = match self.settings.remember_project(&explorer.root) {
            Ok(()) => Message::new("status-folder-opened"),
            Err(error) => Message::error("status-project-not-saved", error),
        };
        self.show_workspace(explorer);
        Ok(())
    }

    fn show_workspace(&mut self, explorer: Explorer) {
        self.explorer = Some(explorer);
        self.focus = Focus::Explorer;
    }

    /// Reuses a tab for an already open canonical path to keep edits together.
    fn open_file(&mut self, path: PathBuf) -> io::Result<()> {
        if let Some(index) = self.tabs.iter().position(|tab| tab.document.path == path) {
            self.activate(index);
        } else {
            let document = Document::open(path)?;
            self.tabs.push(Tab {
                syntax: SyntaxHighlight::for_path(&document.path),
                document,
                top: 0,
                left: 0,
                reveal_cursor: true,
            });
            self.active = Some(self.tabs.len() - 1);
            self.focus = Focus::Editor;
            self.status = Message::new("status-file-opened");
        }
        Ok(())
    }

    fn save_active(&mut self) {
        self.status = match self.active_tab_mut() {
            None => Message::new("status-no-active-file"),
            Some(tab) if !tab.document.is_dirty() => Message::new("status-no-changes"),
            Some(tab) => match tab.document.save() {
                Ok(()) => Message::new("status-file-saved"),
                Err(error) => Message::error("status-save-error", error),
            },
        };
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
        self.status = if failed > 0 {
            Message::new("status-save-all-error")
                .with("saved", saved)
                .with("failed", failed)
                .with("detail", first_failure)
        } else if saved > 0 {
            Message::new("status-save-all").with("saved", saved)
        } else {
            Message::new("status-no-changes")
        };
    }
}

/// Supplies a friendly display name, including for filesystem roots.
pub(crate) fn file_name(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
}
