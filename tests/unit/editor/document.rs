//! Verifies document saves, text encoding, and external change detection.
//!
//! Temporary files let the tests assert exact bytes on disk separately from
//! editable text and ensure a conflicting save keeps the local buffer.

use std::{fs, io};

use super::{DiskChange, Document};

#[test]
fn saves_utf8_signature_and_preserves_line_endings() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("example.txt");
    fs::write(&path, "\u{feff}alpha\r\nbeta\n")?;
    let mut document = Document::open(path.canonicalize()?)?;
    document.buffer.insert("é");
    document
        .buffer
        .insert_newline(super::text::Indentation::Plain);
    document.save()?;
    assert!(!document.is_dirty());
    assert_eq!(fs::read_to_string(path)?, "\u{feff}é\r\nalpha\r\nbeta\n");
    Ok(())
}

#[test]
fn keeps_dirty_text_when_another_tool_replaces_the_file() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("example.txt");
    fs::write(&path, "before")?;
    let mut document = Document::open(path.canonicalize()?)?;
    fs::write(&path, "external")?;
    assert!(document.refresh() == DiskChange::Reloaded);

    document.buffer.insert("local ");
    fs::write(&path, "new external")?;
    assert!(document.save().is_err());
    assert!(document.disk_conflict);
    assert_eq!(document.buffer.as_str(), "local external");
    assert_eq!(fs::read_to_string(&path)?, "new external");
    fs::remove_file(&path)?;
    assert!(document.save().is_err());
    assert!(!path.exists());
    Ok(())
}
