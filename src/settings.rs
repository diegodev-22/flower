//! Stores Noria's interface language in the user's platform config directory.
//!
//! The setting stores only a locale identifier. Missing, unreadable, or
//! unsupported values select English until the user saves a preference.

use std::{fs, io::Read, path::PathBuf};

use directories::ProjectDirs;

use crate::i18n::Language;

#[derive(Default)]
pub(crate) struct Settings {
    pub(crate) language: Language,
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
        Self { language }
    }
}
