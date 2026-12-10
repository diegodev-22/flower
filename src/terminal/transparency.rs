//! Manages the opacity of Flower's dedicated Windows Terminal profile.
//!
//! Windows Terminal reloads profile changes for existing tabs. Keeping the
//! percentage in its settings gives all Flower profile tabs one shared value.
//! Shell tabs can register the dedicated profile. Only tabs already using it
//! offer a slider, so changing transparency needs no tab switch.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use jsonc_parser::{
    ParseOptions,
    cst::{CstArray, CstInputValue, CstObject, CstRootNode},
};

use crate::app::{TransparencyDraft, TransparencyUpdate};

const PROFILE_ID: &str = "{6b7bed50-c825-4621-9d55-bbea8874d2f5}";
const SETTINGS_FILE: &str = "settings.json";
const STORE_PACKAGE: &str = "Microsoft.WindowsTerminal_8wekyb3d8bbwe";
const PREVIEW_PACKAGE: &str = "Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe";

pub(super) struct Transparency {
    settings: Option<PathBuf>,
    pub(super) dedicated_tab: bool,
}

impl Transparency {
    /// Finds the host configuration without assuming that Store and Preview share it.
    pub(super) fn detect() -> Self {
        let profile = env::var("WT_PROFILE_ID").ok();
        let windows_terminal = env::var_os("WT_SESSION").is_some_and(|id| !id.is_empty());
        Self {
            settings: windows_terminal
                .then(|| settings_path(profile.as_deref()))
                .flatten(),
            dedicated_tab: windows_terminal
                && profile.is_some_and(|id| id.eq_ignore_ascii_case(PROFILE_ID)),
        }
    }

    /// Shows setup in shell tabs and the current percentage in Flower tabs.
    pub(super) fn draft(&self) -> Option<TransparencyDraft> {
        let text = fs::read_to_string(self.settings.as_ref()?).ok()?;
        let (_, root) = parse(&text).ok()?;
        let profile = profile_list(&root, false)
            .ok()?
            .and_then(|list| find_profile(&list, PROFILE_ID));
        if !self.dedicated_tab {
            return Some(if profile.is_some() {
                TransparencyDraft::ProfileReady
            } else {
                TransparencyDraft::Prepare(false)
            });
        }
        let opacity = profile
            .and_then(|profile| profile.get("opacity")?.value()?.as_number_lit())
            .and_then(|value| value.to_string().parse::<u8>().ok())
            .filter(|&value| value <= 100)
            .unwrap_or(100);
        let percent = 100 - opacity;
        Some(TransparencyDraft::Slider {
            initial: percent,
            current: percent,
        })
    }

    /// Prepares the dedicated profile or updates its opacity.
    ///
    /// # Errors
    ///
    /// Returns an error if the settings file cannot be read or replaced, its
    /// profile list is invalid, or a concurrent terminal edit was detected.
    pub(super) fn apply(&self, update: TransparencyUpdate) -> io::Result<()> {
        let path = self
            .settings
            .as_deref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let folder = path
            .parent()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join("flower-profile.lock"))?;
        lock.lock()?;
        let previous = fs::read_to_string(path)?;
        let executable = env::current_exe()?;
        let updated = update_profile(&previous, update, &executable)?;
        if updated == previous {
            return Ok(());
        }
        if fs::read_to_string(path)? != previous {
            return Err(io::Error::other(
                "Windows Terminal settings changed during Apply",
            ));
        }
        crate::settings::write_atomically(folder, SETTINGS_FILE, updated.as_bytes())
    }
}

fn settings_path(profile: Option<&str>) -> Option<PathBuf> {
    if let Some(folder) = env::var_os("WT_SETTINGS_DIR").filter(|folder| !folder.is_empty()) {
        let path = PathBuf::from(folder).join(SETTINGS_FILE);
        return path.is_file().then_some(path);
    }
    let local = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    let mut candidates = [
        local
            .join("Packages")
            .join(STORE_PACKAGE)
            .join("LocalState"),
        local
            .join("Packages")
            .join(PREVIEW_PACKAGE)
            .join("LocalState"),
        local.join("Microsoft/Windows Terminal"),
    ]
    .into_iter()
    .map(|folder| folder.join(SETTINGS_FILE))
    .filter(|path| path.is_file())
    .collect::<Vec<_>>();
    if candidates.len() != 1 {
        let profile = profile?;
        candidates.retain(|path| {
            fs::read_to_string(path)
                .ok()
                .and_then(|text| parse(&text).ok())
                .and_then(|(_, root)| profile_list(&root, false).ok().flatten())
                .is_some_and(|list| find_profile(&list, profile).is_some())
        });
    }
    (candidates.len() == 1).then(|| candidates.remove(0))
}

fn parse(text: &str) -> io::Result<(CstRootNode, CstObject)> {
    let document = CstRootNode::parse(
        text.strip_prefix('\u{feff}').unwrap_or(text),
        &ParseOptions::default(),
    )
    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let root = document
        .object_value()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Expected a settings object"))?;
    Ok((document, root))
}

/// Accepts the older array form as well as the current defaults/list object.
fn profile_list(root: &CstObject, create: bool) -> io::Result<Option<CstArray>> {
    if let Some(list) = root.array_value("profiles") {
        return Ok(Some(list));
    }
    let profiles = if create {
        root.object_value_or_create("profiles")
    } else {
        root.object_value("profiles")
    };
    let list = profiles.as_ref().and_then(|profiles| {
        if create {
            profiles.array_value_or_create("list")
        } else {
            profiles.array_value("list")
        }
    });
    if list.is_none()
        && (profiles.is_none() && root.get("profiles").is_some()
            || profiles.is_some_and(|profiles| profiles.get("list").is_some()))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid terminal profile list",
        ));
    }
    Ok(list)
}

fn find_profile(list: &CstArray, id: &str) -> Option<CstObject> {
    list.elements()
        .iter()
        .filter_map(|element| element.as_object())
        .find(|profile| {
            profile
                .get("guid")
                .and_then(|guid| guid.value()?.as_string_lit()?.decoded_value().ok())
                .is_some_and(|guid| guid.eq_ignore_ascii_case(id))
        })
}

/// Updates only the dedicated profile while preserving comments and other profiles.
fn update_profile(text: &str, update: TransparencyUpdate, executable: &Path) -> io::Result<String> {
    let bom = if text.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    let (document, root) = parse(text)?;
    let list = profile_list(&root, true)?
        .ok_or_else(|| io::Error::other("Could not create the terminal profile list"))?;
    let profile = if let Some(profile) = find_profile(&list, PROFILE_ID) {
        if update == TransparencyUpdate::PrepareProfile {
            return Ok(text.to_owned());
        }
        profile
    } else {
        let executable = executable.to_str().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Flower executable path is not Unicode",
            )
        })?;
        list.append(CstInputValue::Object(vec![
            ("guid".into(), CstInputValue::String(PROFILE_ID.into())),
            ("name".into(), CstInputValue::String(crate::BRAND.into())),
            (
                "commandline".into(),
                CstInputValue::String(format!("\"{executable}\"")),
            ),
            ("useAcrylic".into(), CstInputValue::Bool(false)),
        ]))
        .as_object()
        .ok_or_else(|| io::Error::other("Could not create the Flower profile"))?
    };
    let opacity = match update {
        TransparencyUpdate::PrepareProfile => 100,
        TransparencyUpdate::SetPercent(percent) => 100 - percent.min(100),
    };
    let unfocused = profile
        .object_value_or_create("unfocusedAppearance")
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Invalid unfocused appearance")
        })?;
    for appearance in [profile, unfocused] {
        let value = CstInputValue::Number(opacity.to_string());
        if let Some(property) = appearance.get("opacity") {
            property.set_value(value);
        } else {
            appearance.append("opacity", value);
        }
    }
    Ok(format!("{bom}{document}"))
}

#[cfg(test)]
#[path = "../../tests/unit/terminal_transparency.rs"]
mod tests;
