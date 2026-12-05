//! Exercises the native picker controls without opening an operating-system dialog.
//!
//! Tests inspect the pending picker request and feed the selected path back
//! to the application, covering the handoff on both sides of the native UI.

use std::{fs, io};

use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};

use super::{App, Command, Overlay, click, key, render};

#[test]
fn requests_file_and_folder_pickers_from_the_dialog_controls() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let mut app = App::new(folder.path().to_path_buf());
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");

    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Char('o'), KeyModifiers::CONTROL);
    let screen = render(&mut terminal, &mut app);
    assert!(!screen.browse.is_empty());
    click(&mut app, &screen, screen.browse);
    assert_eq!(app.take_path_picker_request(), Some(Command::OpenFile));
    assert!(matches!(app.overlay, Overlay::OpenPath { .. }));

    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    key(
        &mut app,
        &screen,
        KeyCode::Char('o'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Char('b'), KeyModifiers::CONTROL);
    assert_eq!(app.take_path_picker_request(), Some(Command::OpenFolder));
    assert!(matches!(app.overlay, Overlay::OpenPath { .. }));
    Ok(())
}

#[test]
fn opens_a_picker_result_and_uses_the_workspace_as_its_start_directory() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("picked.txt");
    fs::write(&file, "picked")?;
    let mut app = App::new(folder.path().to_path_buf());
    assert_eq!(app.path_picker_directory(), folder.path());
    app.command(Command::OpenFile);
    app.accept_path_picker_selection(Command::OpenFile, file.clone());
    assert_eq!(app.tabs[0].document.path, fs::canonicalize(file)?);
    assert!(matches!(app.overlay, Overlay::None));
    Ok(())
}
