//! Opens native file and folder pickers for path commands.
//!
//! The caller must suspend the terminal session before showing a picker and
//! restore it afterward, so native dialogs never appear over the alternate
//! screen or leave raw input enabled.
//! The chosen path returns to the application for the usual open workflow,
//! including any confirmation required before changing projects.

use std::path::{Path, PathBuf};

use rfd::FileDialog;

use crate::app::Command;

/// Shows the native picker matching a File menu command.
///
/// Starts in `directory` when it still exists. Returns `None` when the user
/// cancels the picker.
pub(crate) fn pick_path(command: Command, directory: &Path, title: &str) -> Option<PathBuf> {
    let dialog = FileDialog::new().set_title(title);
    let dialog = if directory.is_dir() {
        dialog.set_directory(directory)
    } else {
        dialog
    };
    match command {
        Command::OpenFile => dialog.pick_file(),
        Command::OpenFolder => dialog.pick_folder(),
        _ => None,
    }
}
