//! Stores Noria's interface language in the user's platform config directory.
//!
//! The setting stores only a locale identifier. Missing, unreadable, or
//! unsupported values select English until the user saves a preference.

use std::{
    fs,
    io::{self, Read, Write},
    path::PathBuf,
};

use directories::ProjectDirs;

use crate::i18n::Language;

#[derive(Default)]
pub(crate) struct Settings {
    pub(crate) language: Language,
    path: Option<PathBuf>,
}

impl Settings {
    /// Loads settings from the OS user configuration directory.
    pub(crate) fn load() -> Self {
        ProjectDirs::from("", "", "Noria").map_or_else(Self::default, |project| {
            Self::at(project.config_dir().join("language"))
        })
    }

    pub(crate) fn at(path: PathBuf) -> Self {
        let mut text = String::new();
        let loaded = fs::File::open(&path).and_then(|file| file.take(64).read_to_string(&mut text));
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
            path: Some(path),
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
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let folder = path
            .parent()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        fs::create_dir_all(folder)?;
        let mut pending = tempfile::NamedTempFile::new_in(folder)?;
        writeln!(pending, "{}", language.id())?;
        pending.as_file().sync_all()?;
        pending.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}
