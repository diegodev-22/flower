//! Covers profile edits without touching the user's Windows Terminal settings.

use super::{PROFILE_ID, Transparency, TransparencyDraft, TransparencyUpdate, update_profile};
use std::{fs, io, path::Path};

use TransparencyUpdate::{PrepareProfile, SetPercent};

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
    let created = update_profile(original, PrepareProfile, executable)?;
    assert!(created.starts_with("\u{feff}// keep this comment\n"));
    assert!(created.contains("// the user's shell"));
    assert!(created.contains("{ \"name\": \"PowerShell\", \"opacity\": 70 }"));
    assert!(created.contains("\"defaults\": { \"opacity\": 90 }"));
    assert!(created.contains(r#"\"C:\\Program Files\\Flower\\flower.exe\""#));
    assert_eq!(created.matches(PROFILE_ID).count(), 1);
    assert_eq!(created.matches(r#""opacity": 100"#).count(), 2);

    let enabled = update_profile(&created, SetPercent(35), executable)?;
    assert_eq!(enabled.matches(r#""opacity": 65"#).count(), 2);
    assert_eq!(
        update_profile(&enabled, PrepareProfile, executable)?,
        enabled
    );
    assert_eq!(
        update_profile(&enabled, SetPercent(35), executable)?,
        enabled
    );

    let disabled = update_profile(&enabled, SetPercent(0), executable)?;
    assert_eq!(disabled.matches(r#""opacity": 100"#).count(), 2);
    assert_eq!(disabled.matches(PROFILE_ID).count(), 1);
    assert!(disabled.contains(r#"{ "name": "PowerShell", "opacity": 70 }"#));
    Ok(())
}

#[test]
fn reads_the_shared_percentage_and_does_not_replace_invalid_settings() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("settings.json");
    let mut transparency = Transparency {
        settings: Some(path.clone()),
        dedicated_tab: false,
    };
    fs::write(&path, r#"{"profiles": []}"#)?;
    assert_eq!(
        transparency.draft(),
        Some(TransparencyDraft::Prepare(false))
    );
    transparency.apply(PrepareProfile)?;
    assert_eq!(transparency.draft(), Some(TransparencyDraft::ProfileReady));
    transparency.dedicated_tab = true;
    for percent in [0, 100, 0] {
        transparency.apply(SetPercent(percent))?;
        assert_eq!(
            transparency.draft(),
            Some(TransparencyDraft::Slider {
                initial: percent,
                current: percent,
            })
        );
    }

    let malformed = r#"{"profiles": {"list": 42}}"#;
    fs::write(&path, malformed)?;
    assert!(transparency.apply(SetPercent(60)).is_err());
    assert_eq!(fs::read_to_string(path)?, malformed);
    Ok(())
}
