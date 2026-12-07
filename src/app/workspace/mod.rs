//! Resolves open paths and coordinates project changes and native file pickers.
//!
//! A pending project is applied only after the existing discard workflow
//! accepts the switch. Session restoration shares these startup paths.
//! A relative path is interpreted against the open project when available,
//! or the launch directory otherwise.

mod session;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{editor::text::TextBuffer, i18n::Message};

use super::{App, Command, DiscardAction, Explorer, Focus, Overlay};

impl App {
    /// Accepts the same paths as the File menu, including non-Unicode paths.
    pub(super) fn open_startup_path(&mut self, path: &Path) {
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

    /// Resolves relative paths from the open workspace or the launch directory.
    fn resolve(&self, path: &Path) -> io::Result<PathBuf> {
        let base = self
            .explorer
            .as_ref()
            .map_or(self.cwd.as_path(), |explorer| &explorer.root);
        fs::canonicalize(base.join(path))
    }

    /// Submits the manual path field, leaving the dialog open on failure.
    pub(super) fn submit_path(&mut self) {
        let Overlay::OpenPath { command, input, .. } = &self.overlay else {
            return;
        };
        let (command, text) = (*command, input.as_str().to_owned());
        if self.open_path(command, &text) && matches!(self.overlay, Overlay::OpenPath { .. }) {
            self.overlay = Overlay::None;
        }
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
            self.set_explorer_collapsed(false);
            self.focus = Focus::Explorer;
            self.status = None;
        } else {
            self.pending_project = Some(Explorer::open(path)?);
            self.request_discard(DiscardAction::SwitchProject);
        }
        Ok(())
    }

    /// Remembers and displays an accepted workspace.
    pub(super) fn open_workspace(&mut self, explorer: Explorer) {
        self.search = Default::default();
        self.explorer = Some(explorer);
        self.set_explorer_collapsed(false);
        self.focus = Focus::Explorer;
        self.status = None;
        self.refresh_source_control(false);
        self.checkpoint_workspace();
    }
}
