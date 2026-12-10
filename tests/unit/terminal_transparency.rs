//! Covers profile edits without touching the user's Windows Terminal settings.

use super::{PROFILE_ID, Transparency, terminal_argument, update_profile};
use std::{fs, io, path::Path};

#[test]
fn adds_and_updates_only_the_flower_profile() -> io::Result<()> {
    let original = concat!(
        "\u{feff}// keep this comment\n{\n",
        "  \"profiles\": {\n",
        "    \"defaults\": { \"opacity\": 90 },\n",
        "    \"list\": [\n",
        "      // the user's shell\n",
        "      { \"name\": \"PowerShell\", \"opacity\": 70 },\n",
        "    ],\n",
        "  },\n",
        "}\n",
    );
    let executable = Path::new(r"C:\Program Files\Flower\flower.exe");
    assert_eq!(update_profile(original, 0, executable)?, original);
    let created = update_profile(original, 35, executable)?;
    assert!(created.starts_with("\u{feff}// keep this comment\n"));
    assert!(created.contains("// the user's shell"));
    assert!(created.contains("{ \"name\": \"PowerShell\", \"opacity\": 70 }"));
    assert!(created.contains("\"defaults\": { \"opacity\": 90 }"));
    assert!(created.contains(r#"\"C:\\Program Files\\Flower\\flower.exe\""#));
    assert_eq!(created.matches(PROFILE_ID).count(), 1);
    assert_eq!(created.matches(r#""opacity": 65"#).count(), 2);
    assert_eq!(update_profile(&created, 35, executable)?, created);

    let disabled = update_profile(&created, 0, executable)?;
    assert_eq!(disabled.matches(r#""opacity": 100"#).count(), 2);
    assert_eq!(disabled.matches(PROFILE_ID).count(), 1);
    assert!(disabled.contains(r#"{ "name": "PowerShell", "opacity": 70 }"#));
    Ok(())
}

#[test]
fn reads_the_shared_percentage_and_does_not_replace_invalid_settings() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("settings.json");
    let transparency = Transparency {
        settings: Some(path.clone()),
        dedicated_tab: true,
    };
    fs::write(&path, r#"{"profiles": []}"#)?;
    assert_eq!(transparency.current(), Some(0));
    assert!(transparency.apply(100)?);
    assert_eq!(transparency.current(), Some(100));
    assert!(!transparency.apply(100)?);
    assert!(transparency.apply(0)?);
    assert_eq!(transparency.current(), Some(0));

    let malformed = r#"{"profiles": {"list": 42}}"#;
    fs::write(&path, malformed)?;
    assert!(transparency.apply(60).is_err());
    assert_eq!(fs::read_to_string(path)?, malformed);
    Ok(())
}

#[test]
fn keeps_semicolons_inside_windows_terminal_path_arguments() {
    let path = Path::new(r"C:\Work; flower\main;example.rs");
    assert_eq!(
        terminal_argument(path),
        r"C:\Work\; flower\main\;example.rs"
    );
}
