//! Manages the opacity of Flower's dedicated Windows Terminal profile.
//!
//! Windows Terminal reloads profile changes for existing tabs. Keeping the
//! percentage in its settings gives all Flower profile tabs one shared value.
//! Applying transparency in a shell tab opens Flower in the same window
//! using the dedicated profile, leaving the original session open.

use std::{
    env,
    ffi::OsString,
    fs, io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use jsonc_parser::{
    ParseOptions,
    cst::{CstArray, CstInputValue, CstObject, CstRootNode},
};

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

    /// Reads the current transparency percentage, or hides the slider if the host is unknown.
    pub(super) fn current(&self) -> Option<u8> {
        let text = fs::read_to_string(self.settings.as_ref()?).ok()?;
        let (_, root) = parse(&text).ok()?;
        let profile = profile_list(&root, false)
            .ok()?
            .and_then(|list| find_profile(&list, PROFILE_ID));
        let opacity = profile
            .and_then(|profile| profile.get("opacity")?.value()?.as_number_lit())
            .and_then(|value| value.to_string().parse::<u8>().ok())
            .filter(|&value| value <= 100)
            .unwrap_or(100);
        Some(100 - opacity)
    }

    /// Saves the slider value as opacity in the dedicated profile.
    ///
    /// # Errors
    ///
    /// Returns an error if the settings file cannot be read or replaced, its
    /// profile list is invalid, or a concurrent terminal edit was detected.
    ///
    /// Returns `true` when Windows Terminal needs to reload the written settings.
    pub(super) fn apply(&self, percent: u8) -> io::Result<bool> {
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
        let updated = update_profile(&previous, percent, &executable)?;
        if updated == previous {
            return Ok(false);
        }
        if fs::read_to_string(path)? != previous {
            return Err(io::Error::other(
                "Windows Terminal settings changed during Apply",
            ));
        }
        crate::settings::write_atomically(folder, SETTINGS_FILE, updated.as_bytes())?;
        Ok(true)
    }

    /// Starts a dedicated tab in the most recently active Windows Terminal window.
    ///
    /// The original tab stays open. An optional startup path reopens the project
    /// or standalone file from disk.
    ///
    /// # Errors
    ///
    /// Returns an error if the Terminal launcher or the current executable cannot be started.
    pub(super) fn open_tab(&self, directory: &Path, startup: Option<&Path>) -> io::Result<()> {
        let local =
            env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let mut launcher = PathBuf::from(local).join("Microsoft/WindowsApps");
        // Use the same edition that reloaded the profile when both are installed.
        if let Some(package) = self.settings.as_deref().and_then(|settings| {
            settings
                .ancestors()
                .filter_map(Path::file_name)
                .find(|name| *name == STORE_PACKAGE || *name == PREVIEW_PACKAGE)
        }) {
            launcher.push(package);
        }
        let executable = env::current_exe()?;
        Command::new(launcher.join("wt.exe"))
            .args([
                "--window",
                "0",
                "new-tab",
                "--profile",
                PROFILE_ID,
                "-d",
                ".",
                "--",
            ])
            .arg(terminal_argument(&executable))
            .args(startup.map(terminal_argument))
            .current_dir(directory)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
}

/// Protects literal semicolons from Windows Terminal's command separator parser.
fn terminal_argument(path: &Path) -> OsString {
    let mut argument = Vec::new();
    for unit in path.as_os_str().encode_wide() {
        if unit == u16::from(b';') {
            argument.push(u16::from(b'\\'));
        }
        argument.push(unit);
    }
    OsString::from_wide(&argument)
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
fn update_profile(text: &str, percent: u8, executable: &Path) -> io::Result<String> {
    let bom = if text.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    let (document, root) = parse(text)?;
    let Some(list) = profile_list(&root, percent != 0)? else {
        return Ok(text.to_owned());
    };
    let profile = if let Some(profile) = find_profile(&list, PROFILE_ID) {
        profile
    } else if percent == 0 {
        return Ok(text.to_owned());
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
    let opacity = 100 - percent.min(100);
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
