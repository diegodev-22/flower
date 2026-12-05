//! Persists machine-local interface layout choices.
//!
//! Saved dimensions are preferences rather than project state and are clamped
//! to the current terminal size when the layout is rendered.

use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use super::write_atomically;

const EXPLORER_WIDTH_FILE: &str = "explorer-width";

/// The terminal edge that holds both the Explorer and Git / GitHub.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ExplorerSide {
    #[default]
    Left,
    Right,
}

impl ExplorerSide {
    pub(crate) const ALL: [Self; 2] = [Self::Left, Self::Right];

    /// Returns the persisted identifier and the localized choice's message key.
    pub(crate) fn details(self) -> (&'static str, &'static str) {
        match self {
            Self::Left => ("left", "settings-explorer-left"),
            Self::Right => ("right", "settings-explorer-right"),
        }
    }
}

pub(super) fn load_explorer_width(folder: &Path) -> Option<u16> {
    let mut text = String::new();
    File::open(folder.join(EXPLORER_WIDTH_FILE))
        .ok()?
        .take(6)
        .read_to_string(&mut text)
        .ok()?;
    text.trim().parse().ok()
}

pub(super) fn save_explorer_width(folder: &Path, width: u16) -> io::Result<()> {
    write_atomically(folder, EXPLORER_WIDTH_FILE, format!("{width}\n").as_bytes())
}
