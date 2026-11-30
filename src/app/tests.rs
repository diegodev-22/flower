//! Exercises commands through the same input and layout used by the terminal.

use std::{fs, io};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{Terminal, backend::TestBackend};

use super::{App, Command, Overlay};
use crate::ui::{self, Screen};

#[test]
fn opens_from_the_file_menu_and_saves_other_tabs_after_a_conflict() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let first = folder.path().join("first.txt");
    let second = folder.path().join("second.txt");
    fs::write(&first, "first")?;
    fs::write(&second, "second")?;

    let mut terminal = Terminal::new(TestBackend::new(100, 25)).expect("test backend initializes");
    let mut app = App::new(folder.path().to_path_buf());
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.file_button);
    let screen = render(&mut terminal, &mut app);
    let (_, open) = screen
        .menu_rows
        .iter()
        .find(|(command, _)| *command == Command::OpenFolder)
        .expect("the File menu includes Open Folder");
    click(&mut app, &screen, *open);
    app.handle(Event::Paste(String::from(".")), &screen);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.explorer.is_some());

    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.explorer_rows);
    app.handle(Event::Paste(String::from("local ")), &screen);
    fs::write(&first, "external")?;

    key(&mut app, &screen, KeyCode::Char('o'), KeyModifiers::CONTROL);
    app.handle(Event::Paste(String::from("second.txt")), &screen);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    app.handle(Event::Paste(String::from("local ")), &screen);
    key(
        &mut app,
        &screen,
        KeyCode::Char('S'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(fs::read_to_string(second)?, "local second");
    assert_eq!(fs::read_to_string(first)?, "external");
    assert!(
        app.status
            .render(app.language())
            .starts_with("Saved: 1 | Failed: 1")
    );

    key(&mut app, &screen, KeyCode::Char('q'), KeyModifiers::CONTROL);
    assert!(matches!(app.overlay, Overlay::ConfirmQuit));
    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    assert!(!app.should_exit);
    Ok(())
}

#[test]
fn renders_overlays_after_shrinking_the_terminal() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("wide.txt");
    fs::write(&path, "雪\tunicode\n")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);

    for (width, height) in [(1, 1), (4, 3), (20, 6)] {
        let mut terminal =
            Terminal::new(TestBackend::new(width, height)).expect("test backend initializes");
        let screen = render(&mut terminal, &mut app);
        key(&mut app, &screen, KeyCode::F(10), KeyModifiers::NONE);
        let screen = render(&mut terminal, &mut app);
        key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
        app.handle(Event::Paste(String::from("long directory name")), &screen);
        let screen = render(&mut terminal, &mut app);
        key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    }
    Ok(())
}

#[test]
fn selects_copies_and_pastes_between_the_editor_and_path_dialog() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("first.txt");
    fs::write(&path, "second.txt\r\nanother line")?;
    fs::write(folder.path().join("second.txt"), "opened")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(100, 25)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let control = KeyModifiers::CONTROL;
    key(&mut app, &screen, KeyCode::Char('a'), control);
    let screen = render(&mut terminal, &mut app);
    assert_eq!(
        terminal.backend().buffer()[(screen.editor_text.x, screen.editor_text.y)].bg,
        ratatui::style::Color::Rgb(64, 64, 64)
    );
    key(&mut app, &screen, KeyCode::Char('c'), control);
    key(&mut app, &screen, KeyCode::Char('o'), control);
    app.handle(Event::Paste(String::from("wrong.txt")), &screen);
    key(&mut app, &screen, KeyCode::Char('a'), control);
    key(&mut app, &screen, KeyCode::Char('v'), control);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    let buffer = &app
        .active_tab()
        .expect("second file opened")
        .document
        .buffer;
    assert_eq!(buffer.as_str(), "opened");

    key(&mut app, &screen, KeyCode::End, KeyModifiers::NONE);
    key(
        &mut app,
        &screen,
        KeyCode::Left,
        control | KeyModifiers::SHIFT,
    );
    key(&mut app, &screen, KeyCode::Char('x'), control);
    let buffer = &app
        .active_tab()
        .expect("second file remains active")
        .document
        .buffer;
    assert!(buffer.as_str().is_empty());
    key(&mut app, &screen, KeyCode::Char('v'), control);
    let buffer = &app
        .active_tab()
        .expect("second file remains active")
        .document
        .buffer;
    assert_eq!(buffer.as_str(), "opened");
    Ok(())
}

#[test]
fn extends_the_editor_selection_with_all_four_control_shift_arrows() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("sample.txt");
    fs::write(&path, "first word\r\nnext line\r\nlast row")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let screen = Screen::default();
    let arrows = KeyModifiers::CONTROL | KeyModifiers::SHIFT;

    key(&mut app, &screen, KeyCode::Right, arrows);
    assert_eq!(active_selection(&app), Some("first"));
    key(&mut app, &screen, KeyCode::Left, arrows);
    assert_eq!(active_selection(&app), None);
    key(&mut app, &screen, KeyCode::Down, arrows);
    assert_eq!(active_selection(&app), Some("first word\r\n"));
    key(&mut app, &screen, KeyCode::Down, arrows);
    assert_eq!(active_selection(&app), Some("first word\r\nnext line\r\n"));
    key(&mut app, &screen, KeyCode::Up, arrows);
    assert_eq!(active_selection(&app), Some("first word\r\n"));
    key(&mut app, &screen, KeyCode::Up, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Up, arrows);
    assert_eq!(active_selection(&app), Some("irst word\r\nn"));
    Ok(())
}

fn active_selection(app: &App) -> Option<&str> {
    app.active_tab()?.document.buffer.selected_text()
}

fn render(terminal: &mut Terminal<TestBackend>, app: &mut App) -> Screen {
    let mut screen = Screen::default();
    terminal
        .draw(|frame| screen = ui::draw(frame, app))
        .expect("test backend renders");
    screen
}

fn key(app: &mut App, screen: &Screen, code: KeyCode, modifiers: KeyModifiers) {
    app.handle(Event::Key(KeyEvent::new(code, modifiers)), screen);
}

fn click(app: &mut App, screen: &Screen, area: ratatui::layout::Rect) {
    app.handle(
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: area.x,
            row: area.y,
            modifiers: KeyModifiers::NONE,
        }),
        screen,
    );
}
