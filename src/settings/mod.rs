//! Stores preferences and workspace state in the user's platform directories.
//!
//! The language is a configuration value. The last project is machine-local
//! state because an absolute path may not exist on another computer.

mod workspace;

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use directories::ProjectDirs;

use crate::i18n::Language;

#[derive(Default)]
pub(crate) struct Settings {
    pub(crate) language: Language,
    config_dir: Option<PathBuf>,
    state_dir: Option<PathBuf>,
}

impl Settings {
    /// Locates the OS user directories and loads the interface preference.
    pub(crate) fn load() -> Self {
        ProjectDirs::from("", "", "Noria").map_or_else(Self::default, |project| {
            Self::at(
                project.config_dir().to_path_buf(),
                project.data_local_dir().to_path_buf(),
            )
        })
    }

    pub(crate) fn at(config_dir: PathBuf, state_dir: PathBuf) -> Self {
        let mut text = String::new();
        let loaded = fs::File::open(config_dir.join("language"))
            .and_then(|file| file.take(64).read_to_string(&mut text));
        let language = loaded
            .ok()
            .and_then(|_| {
                Language::ALL
                    .into_iter()
                    .find(|language| language.id() == text.trim())
            })
            .unwrap_or_default();
        Self {
            language,
            config_dir: Some(config_dir),
            state_dir: Some(state_dir),
        }
    }

    /// Applies the language immediately and stores it for subsequent sessions.
    ///
    /// # Errors
    ///
    /// Returns an error if the preference cannot be written. The selected
    /// language still applies for the current session.
    pub(crate) fn set_language(&mut self, language: Language) -> io::Result<()> {
        self.language = language;
        let folder = self
            .config_dir
            .as_deref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        write_atomically(
            folder,
            "language",
            format!("{}\n", language.id()).as_bytes(),
        )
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
