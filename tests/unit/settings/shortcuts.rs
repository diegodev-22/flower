//! Verifies shortcut normalization, context conflicts, and disk round-trips.

use super::*;

#[test]
fn defaults_do_not_conflict_in_overlapping_contexts() {
    let shortcuts = Shortcuts::default();
    for item in bindings() {
        for other in bindings().filter(|other| item.id != other.id) {
            assert!(
                item.contexts & other.contexts == 0 || shortcuts.key(item) != shortcuts.key(other),
                "{} conflicts with {}",
                item.id,
                other.id
            );
        }
    }
}

#[test]
fn reopens_swapped_shortcuts_and_refuses_to_reset_into_a_conflict() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let row = |label| {
        (0..SHORTCUT_ROWS.len())
            .find(|&row| binding(row).is_some_and(|item| item.id == label))
            .unwrap()
    };
    let save = row("command-save");
    let open = row("command-open-file");
    let key = |character| Some(Chord::from_event(KeyEvent::new(Char(character), CTRL)));

    Shortcuts::save(folder.path(), save, key('k')).unwrap();
    Shortcuts::save(folder.path(), open, key('s')).unwrap();
    Shortcuts::save(folder.path(), save, key('o')).unwrap();
    let restored = Shortcuts::load(folder.path())?;
    assert_eq!(restored.display("command-save"), "Ctrl+O");
    assert_eq!(restored.display("command-open-file"), "Ctrl+S");
    assert_eq!(
        Shortcuts::save(folder.path(), save, None).err(),
        Some(ShortcutError::Conflict { row: open })
    );
    assert_eq!(
        Shortcuts::load(folder.path())?.display("command-save"),
        "Ctrl+O"
    );
    Ok(())
}
