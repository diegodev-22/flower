//! Stores preferences and workspace state in the user's platform directories.
//!
//! Interface preferences use stable identifiers. The last project is
//! machine-local state because an absolute path may not exist elsewhere.

mod border_color;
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

/// The editable choices shown in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Preferences {
    pub(crate) language: Language,
    pub(crate) border_color: BorderColor,
    pub(crate) wrap_lines: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::default(),
            border_color: BorderColor::default(),
            wrap_lines: true,
        }
    }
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
        let preferences = Preferences {
            language,
            border_color,
            wrap_lines: read_preference(&config_dir, "wrap-lines")
                .as_deref()
                .map(str::trim)
                != Some("false"),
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
        let wrap = if preferences.wrap_lines != self.saved_preferences.wrap_lines {
            let value = if preferences.wrap_lines {
                "true"
            } else {
                "false"
            };
            self.write_preference("wrap-lines", value)
                .map(|()| self.saved_preferences.wrap_lines = preferences.wrap_lines)
        } else {
            Ok(())
        };
        language.and(border).and(wrap)
    }

    fn write_preference(&self, name: &str, value: &str) -> io::Result<()> {
        let folder = self
            .config_dir
            .as_deref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        write_atomically(folder, name, format!("{value}\n").as_bytes())
    }

    /// Loads the last project path, ignoring absent or invalid state.
    pub(crate) fn last_project(&self) -> Option<PathBuf> {
        workspace::load(self.state_dir.as_deref()?)
    }

    /// Remembers a successfully opened project for the next startup.
    ///
    /// # Errors
    ///
    /// Returns an error if the local state directory is unavailable or the
    /// path cannot be stored. This does not affect the open project.
    pub(crate) fn remember_project(&self, path: &Path) -> io::Result<()> {
        let folder = self
            .state_dir
            .as_deref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        workspace::save(folder, path)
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
