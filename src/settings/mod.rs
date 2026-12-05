//! Stores preferences and workspace state in the user's platform directories.
//!
//! Interface preferences use stable identifiers. The last project is
//! machine-local state because an absolute path may not exist elsewhere.
//! Live preferences and successfully saved preferences are tracked separately
//! so a failed write can be retried without reverting the user's choices.

mod border_color;
mod editing;
mod interface;
mod workspace;

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use directories::ProjectDirs;

use crate::i18n::Language;
pub(crate) use border_color::BorderColor;
pub(crate) use editing::{EditingOption, EditingPreferences};
pub(crate) use interface::ExplorerSide;
pub(crate) use workspace::{
    PanelSession, ProjectSession, SessionFocus, WorkspaceSession, WorkspaceStore,
};

/// The editable choices shown in Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Preferences {
    pub(crate) language: Language,
    pub(crate) border_color: BorderColor,
    pub(crate) explorer_side: ExplorerSide,
    pub(crate) editing: EditingPreferences,
}

#[derive(Default)]
pub(crate) struct Settings {
    pub(crate) preferences: Preferences,
    saved_preferences: Preferences,
    pub(crate) explorer_width: Option<u16>,
    config_dir: Option<PathBuf>,
    state_dir: Option<PathBuf>,
}

impl Settings {
    /// Locates the OS user directories and loads the interface preferences.
    pub(crate) fn load() -> Self {
        ProjectDirs::from("", "", "Noria").map_or_else(Self::default, |project| {
            Self::at(
                project.config_dir().to_path_buf(),
                project.data_local_dir().to_path_buf(),
            )
        })
    }

    pub(crate) fn at(config_dir: PathBuf, state_dir: PathBuf) -> Self {
        let language = read_preference(&config_dir, "language")
            .and_then(|text| {
                Language::ALL
                    .into_iter()
                    .find(|language| language.id() == text.trim())
            })
            .unwrap_or_default();
        let border_color = read_preference(&config_dir, "border-color")
            .and_then(|text| {
                BorderColor::ALL
                    .into_iter()
                    .find(|color| color.details().0 == text.trim())
            })
            .unwrap_or_default();
        let explorer_side = read_preference(&config_dir, "explorer-side")
            .and_then(|text| {
                ExplorerSide::ALL
                    .into_iter()
                    .find(|side| side.details().0 == text.trim())
            })
            .unwrap_or_default();
        let mut editing = EditingPreferences::default();
        for option in EditingOption::ALL {
            let enabled = read_preference(&config_dir, option.file_name())
                .as_deref()
                .map(str::trim)
                != Some("false");
            editing.set(option, enabled);
        }
        let preferences = Preferences {
            language,
            border_color,
            explorer_side,
            editing,
        };
        Self {
            preferences,
            saved_preferences: preferences,
            explorer_width: interface::load_explorer_width(&state_dir),
            config_dir: Some(config_dir),
            state_dir: Some(state_dir),
        }
    }

    /// Applies the choices immediately and saves each changed preference.
    ///
    /// # Errors
    ///
    /// Returns the first write error after attempting the changed preferences.
    /// Unwritten choices still apply and are retried on the next Apply.
    pub(crate) fn apply(&mut self, preferences: Preferences) -> io::Result<()> {
        self.preferences = preferences;
        let language = if preferences.language != self.saved_preferences.language {
            self.write_preference("language", preferences.language.id())
                .map(|()| self.saved_preferences.language = preferences.language)
        } else {
            Ok(())
        };
        let border = if preferences.border_color != self.saved_preferences.border_color {
            self.write_preference("border-color", preferences.border_color.details().0)
                .map(|()| self.saved_preferences.border_color = preferences.border_color)
        } else {
            Ok(())
        };
        let explorer_side = if preferences.explorer_side != self.saved_preferences.explorer_side {
            self.write_preference("explorer-side", preferences.explorer_side.details().0)
                .map(|()| self.saved_preferences.explorer_side = preferences.explorer_side)
        } else {
            Ok(())
        };
        let mut result = language.and(border).and(explorer_side);
        for option in EditingOption::ALL {
            let enabled = preferences.editing.enabled(option);
            if self.saved_preferences.editing.enabled(option) != enabled {
                let write = self
                    .write_preference(option.file_name(), if enabled { "true" } else { "false" })
                    .map(|()| self.saved_preferences.editing.set(option, enabled));
                result = result.and(write);
            }
        }
        result
    }

    fn write_preference(&self, name: &str, value: &str) -> io::Result<()> {
        let folder = self
            .config_dir
            .as_deref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        write_atomically(folder, name, format!("{value}\n").as_bytes())
    }

    /// Registers an editor instance before it can read or write session state.
    ///
    /// # Errors
    ///
    /// Returns an error if the local directory or instance locks cannot be opened.
    pub(crate) fn workspace_store(&self) -> io::Result<Option<WorkspaceStore>> {
        self.state_dir
            .as_deref()
            .map(WorkspaceStore::register)
            .transpose()
    }

    /// Remembers the explorer width for the next session.
    ///
    /// # Errors
    ///
    /// Returns an error if the local state directory is unavailable or the
    /// width cannot be stored. This does not affect the current layout.
    pub(crate) fn remember_explorer_width(&self, width: u16) -> io::Result<()> {
        let folder = self
            .state_dir
            .as_deref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        interface::save_explorer_width(folder, width)
    }
}

fn read_preference(folder: &Path, name: &str) -> Option<String> {
    let mut text = String::new();
    fs::File::open(folder.join(name))
        .ok()?
        .take(64)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// Replaces a settings file only after its full contents have been written.
///
/// # Errors
///
/// Returns an error if the settings directory or temporary file cannot be
/// created, the contents cannot be written and synced, or replacement fails.
fn write_atomically(folder: &Path, name: &str, contents: &[u8]) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let mut pending = tempfile::NamedTempFile::new_in(folder)?;
    pending.write_all(contents)?;
    pending.as_file().sync_all()?;
    pending
        .persist(folder.join(name))
        .map_err(|error| error.error)?;
    Ok(())
}
