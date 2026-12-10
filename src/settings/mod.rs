//! Stores preferences and workspace state in the user's platform directories.
//!
//! Interface preferences use stable identifiers. The last project is
//! machine-local state because an absolute path may not exist elsewhere.
//! Live preferences and successfully saved preferences are tracked separately
//! so a failed write can be retried without reverting the user's choices.

mod border_color;
mod editing;
mod interface;
pub(crate) mod shortcuts;
mod workspace;

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

use directories::ProjectDirs;
use shortcuts::{Chord, ShortcutError, Shortcuts};

use crate::i18n::Language;
pub(crate) use border_color::BorderColor;
pub(crate) use editing::{EditingOption, EditingPreferences};
pub(crate) use interface::{ExplorerSide, Theme};
pub(crate) use workspace::{
    PanelSession, ProjectSession, SessionFocus, WorkspaceSession, WorkspaceStore,
};

const LEGACY_PROJECT_NAME: &str = "Noria";

/// Uses an existing pre-rename folder if its Flower counterpart has not been created.
fn existing_profile_dir(current: PathBuf, legacy: Option<PathBuf>) -> PathBuf {
    match legacy {
        Some(legacy) if matches!(current.try_exists(), Ok(false)) && legacy.is_dir() => legacy,
        _ => current,
    }
}

/// Locates the local tool bundle, including bundles installed under the previous name.
pub(crate) fn tools_dir() -> Option<PathBuf> {
    let project = ProjectDirs::from("", "", crate::BRAND)?;
    let legacy = ProjectDirs::from("", "", LEGACY_PROJECT_NAME);
    Some(existing_profile_dir(
        project.data_local_dir().join("tools"),
        legacy.map(|project| project.data_local_dir().join("tools")),
    ))
}

/// The editable choices shown in Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Preferences {
    pub(crate) language: Language,
    pub(crate) border_color: BorderColor,
    pub(crate) explorer_side: ExplorerSide,
    pub(crate) theme: Theme,
    pub(crate) hide_explorer: bool,
    pub(crate) auto_hide_menu: bool,
    pub(crate) discord_presence: bool,
    pub(crate) discord_file_name: bool,
    pub(crate) editing: EditingPreferences,
}

impl Preferences {
    fn load(folder: &Path, previous: Self) -> Self {
        let language = read_choice(
            folder,
            "language",
            previous.language,
            Language::English,
            |text| {
                Language::ALL
                    .into_iter()
                    .find(|language| language.id() == text)
            },
        );
        let border_color = read_choice(
            folder,
            "border-color",
            previous.border_color,
            BorderColor::Gray,
            |text| {
                BorderColor::ALL
                    .into_iter()
                    .find(|color| color.details().0 == text)
            },
        );
        let explorer_side = read_choice(
            folder,
            "explorer-side",
            previous.explorer_side,
            ExplorerSide::Left,
            |text| {
                ExplorerSide::ALL
                    .into_iter()
                    .find(|side| side.details().0 == text)
            },
        );
        let theme = read_choice(folder, "theme", previous.theme, Theme::default(), |text| {
            Theme::ALL
                .into_iter()
                .find(|theme| theme.details().0 == text)
        });
        let hide_explorer = read_toggle(folder, "hide-explorer", previous.hide_explorer);
        let auto_hide_menu = read_toggle(folder, "auto-hide-menu", previous.auto_hide_menu);
        let discord_presence = read_toggle(folder, "discord-presence", previous.discord_presence);
        let discord_file_name =
            read_toggle(folder, "discord-file-name", previous.discord_file_name);
        let mut editing = EditingPreferences::default();
        for option in EditingOption::ALL {
            let enabled = read_choice(
                folder,
                option.file_name(),
                previous.editing.enabled(option),
                true,
                |text| Some(text != "false"),
            );
            editing.set(option, enabled);
        }
        Self {
            language,
            border_color,
            explorer_side,
            theme,
            hide_explorer,
            auto_hide_menu,
            discord_presence,
            discord_file_name,
            editing,
        }
    }

    /// Incorporates incoming values for fields that have no local edit against the baseline.
    pub(crate) fn rebase(self, baseline: Self, incoming: Self) -> Self {
        let mut updated = incoming;
        if self.language != baseline.language {
            updated.language = self.language;
        }
        if self.border_color != baseline.border_color {
            updated.border_color = self.border_color;
        }
        if self.explorer_side != baseline.explorer_side {
            updated.explorer_side = self.explorer_side;
        }
        if self.theme != baseline.theme {
            updated.theme = self.theme;
        }
        if self.hide_explorer != baseline.hide_explorer {
            updated.hide_explorer = self.hide_explorer;
        }
        if self.auto_hide_menu != baseline.auto_hide_menu {
            updated.auto_hide_menu = self.auto_hide_menu;
        }
        if self.discord_presence != baseline.discord_presence {
            updated.discord_presence = self.discord_presence;
        }
        if self.discord_file_name != baseline.discord_file_name {
            updated.discord_file_name = self.discord_file_name;
        }
        for option in EditingOption::ALL {
            let enabled = self.editing.enabled(option);
            if enabled != baseline.editing.enabled(option) {
                updated.editing.set(option, enabled);
            }
        }
        updated
    }
}

#[derive(Default)]
pub(crate) struct Settings {
    pub(crate) preferences: Preferences,
    pub(crate) shortcuts: Shortcuts,
    saved_preferences: Preferences,
    pub(crate) explorer_width: Option<u16>,
    config_dir: Option<PathBuf>,
    config_modified: Option<SystemTime>,
    state_dir: Option<PathBuf>,
}

impl Settings {
    /// Loads preferences and session paths for the selected profile.
    ///
    /// A nonempty `FLOWER_PROFILE_DIR` uses `config` and `data` below that
    /// directory. Otherwise, the per-user directories are used, retaining
    /// existing settings and session folders created before the rename.
    pub(crate) fn load() -> Self {
        if let Some(profile) = ["FLOWER_PROFILE_DIR", "NORIA_PROFILE_DIR"]
            .into_iter()
            .find_map(|name| std::env::var_os(name).filter(|path| !path.is_empty()))
        {
            let profile = PathBuf::from(profile);
            return Self::at(profile.join("config"), profile.join("data"));
        }
        ProjectDirs::from("", "", crate::BRAND).map_or_else(Self::default, |project| {
            let legacy = ProjectDirs::from("", "", LEGACY_PROJECT_NAME);
            Self::at(
                existing_profile_dir(
                    project.config_dir().to_path_buf(),
                    legacy
                        .as_ref()
                        .map(|project| project.config_dir().to_path_buf()),
                ),
                existing_profile_dir(
                    project.data_local_dir().to_path_buf(),
                    legacy.map(|project| project.data_local_dir().to_path_buf()),
                ),
            )
        })
    }

    pub(crate) fn at(config_dir: PathBuf, state_dir: PathBuf) -> Self {
        let config_modified = config_modified(&config_dir);
        let preferences = Preferences::load(&config_dir, Preferences::default());
        Self {
            preferences,
            shortcuts: Shortcuts::load(&config_dir).unwrap_or_default(),
            saved_preferences: preferences,
            explorer_width: interface::load_explorer_width(&state_dir),
            config_dir: Some(config_dir),
            config_modified,
            state_dir: Some(state_dir),
        }
    }

    /// Reads shared settings and reports whether the keyboard bindings changed.
    ///
    /// The fast check uses the directory timestamp because Flower replaces files
    /// atomically. Periodic forced reads also catch in-place edits and filesystems
    /// with coarse timestamps. Unsaved local preferences are preserved.
    pub(crate) fn sync_preferences(&mut self, force: bool) -> bool {
        let Some(folder) = &self.config_dir else {
            return false;
        };
        let modified = config_modified(folder);
        if !force && modified == self.config_modified {
            return false;
        }
        self.config_modified = modified;
        let saved = Preferences::load(folder, self.saved_preferences);
        self.preferences = self.preferences.rebase(self.saved_preferences, saved);
        self.saved_preferences = saved;
        if let Ok(shortcuts) = Shortcuts::load(folder)
            && self.shortcuts != shortcuts
        {
            self.shortcuts = shortcuts;
            return true;
        }
        false
    }

    /// Saves one override, without changing the active bindings on failure.
    pub(crate) fn save_shortcut(
        &mut self,
        row: usize,
        chord: Option<Chord>,
    ) -> Result<(), ShortcutError> {
        let folder = self.config_dir.as_deref().ok_or(ShortcutError::Storage)?;
        self.shortcuts = Shortcuts::save(folder, row, chord)?;
        Ok(())
    }

    /// Applies the choices immediately and saves each changed preference.
    ///
    /// # Errors
    ///
    /// Returns the first write error after attempting the changed preferences.
    /// Unwritten choices still apply and are retried on the next Apply.
    pub(crate) fn apply(&mut self, preferences: Preferences) -> io::Result<()> {
        // Re-read before saving so a dialog cannot overwrite settings another
        // instance applied while it was open.
        let previous = self.preferences;
        self.sync_preferences(true);
        let preferences = preferences.rebase(previous, self.preferences);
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
        let theme = if preferences.theme != self.saved_preferences.theme {
            self.write_preference("theme", preferences.theme.details().0)
                .map(|()| self.saved_preferences.theme = preferences.theme)
        } else {
            Ok(())
        };
        let explorer_visibility =
            if preferences.hide_explorer != self.saved_preferences.hide_explorer {
                self.write_preference(
                    "hide-explorer",
                    if preferences.hide_explorer {
                        "true"
                    } else {
                        "false"
                    },
                )
                .map(|()| self.saved_preferences.hide_explorer = preferences.hide_explorer)
            } else {
                Ok(())
            };
        let menu_visibility = if preferences.auto_hide_menu != self.saved_preferences.auto_hide_menu
        {
            self.write_preference(
                "auto-hide-menu",
                if preferences.auto_hide_menu {
                    "true"
                } else {
                    "false"
                },
            )
            .map(|()| self.saved_preferences.auto_hide_menu = preferences.auto_hide_menu)
        } else {
            Ok(())
        };
        let discord_presence =
            if preferences.discord_presence != self.saved_preferences.discord_presence {
                self.write_preference(
                    "discord-presence",
                    if preferences.discord_presence {
                        "true"
                    } else {
                        "false"
                    },
                )
                .map(|()| self.saved_preferences.discord_presence = preferences.discord_presence)
            } else {
                Ok(())
            };
        let discord_file_name =
            if preferences.discord_file_name != self.saved_preferences.discord_file_name {
                self.write_preference(
                    "discord-file-name",
                    &preferences.discord_file_name.to_string(),
                )
                .map(|()| self.saved_preferences.discord_file_name = preferences.discord_file_name)
            } else {
                Ok(())
            };
        let mut result = language
            .and(border)
            .and(explorer_side)
            .and(theme)
            .and(explorer_visibility)
            .and(menu_visibility)
            .and(discord_presence)
            .and(discord_file_name);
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

fn config_modified(folder: &Path) -> Option<SystemTime> {
    fs::metadata(folder)
        .and_then(|metadata| metadata.modified())
        .ok()
}

fn read_toggle(folder: &Path, name: &str, previous: bool) -> bool {
    read_choice(folder, name, previous, false, |text| text.parse().ok())
}

fn read_choice<T>(
    folder: &Path,
    name: &str,
    previous: T,
    default: T,
    parse: impl FnOnce(&str) -> Option<T>,
) -> T {
    let mut text = String::new();
    match fs::File::open(folder.join(name)).and_then(|file| file.take(64).read_to_string(&mut text))
    {
        Ok(_) => parse(text.trim()).unwrap_or(default),
        Err(error) if error.kind() == io::ErrorKind::NotFound => default,
        Err(_) => previous,
    }
}

/// Replaces a settings file only after its full contents have been written.
///
/// # Errors
///
/// Returns an error if the settings directory or temporary file cannot be
/// created, the contents cannot be written and synced, or replacement fails.
pub(crate) fn write_atomically(folder: &Path, name: &str, contents: &[u8]) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let mut pending = tempfile::NamedTempFile::new_in(folder)?;
    pending.write_all(contents)?;
    pending.as_file().sync_all()?;
    pending
        .persist(folder.join(name))
        .map_err(|error| error.error)?;
    Ok(())
}
