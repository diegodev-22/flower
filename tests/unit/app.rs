//! Exercises commands through the same input and layout used by the terminal.

#[path = "app/commit_comparison.rs"]
mod commit_comparison;
#[path = "app/completion.rs"]
mod completion;
#[path = "app/editing.rs"]
mod editing;
#[path = "app/editor_split.rs"]
mod editor_split;
#[path = "app/general.rs"]
mod general;
#[path = "app/line_markers.rs"]
mod line_markers;
#[path = "app/markdown.rs"]
mod markdown;
#[path = "app/panels.rs"]
mod panels;
#[path = "app/path_dialog.rs"]
mod path_dialog;
#[path = "app/scroll.rs"]
mod scroll;
#[path = "app/tabs.rs"]
mod tabs;
#[path = "app/workspace.rs"]
mod workspace;
#[path = "app/workspace_session.rs"]
mod workspace_session;

use std::{fs, io};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{Terminal, backend::TestBackend};

use super::{App, Command, DiscardAction, Menu, MenuItem, Overlay};
use crate::{
    i18n::Language,
    settings::Settings,
    ui::{self, Screen},
};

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
    click(&mut app, &screen, menu_target(&screen, Menu::File));
    let screen = render(&mut terminal, &mut app);
    let (_, open) = screen
        .menu_rows
        .iter()
        .find(|(item, _)| *item == MenuItem::File(Command::OpenFolder))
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
        app.status()
            .expect("save report")
            .render(app.language())
            .starts_with("Saved: 1 | Failed: 1")
    );

    key(&mut app, &screen, KeyCode::Char('q'), KeyModifiers::CONTROL);
    assert!(matches!(
        app.overlay,
        Overlay::ConfirmDiscard(DiscardAction::Quit)
    ));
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

#[test]
fn settings_change_and_save_the_language_and_show_localized_shortcuts() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let config_dir = folder.path().join("config");
    let state_dir = folder.path().join("state");
    let language_file = config_dir.join("language");
    let settings = || Settings::at(config_dir.clone(), state_dir.clone());
    let mut app = App::new(folder.path().to_path_buf());
    app.settings = settings();
    let mut terminal = Terminal::new(TestBackend::new(100, 14)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    for code in [KeyCode::F(10), KeyCode::Right, KeyCode::Enter] {
        key(&mut app, &screen, code, KeyModifiers::NONE);
    }
    assert!(matches!(
        app.overlay,
        Overlay::General(ref general) if general.preferences.language == Language::English
    ));
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(app.language(), Language::English);
    assert!(!language_file.exists());

    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, menu_target(&screen, Menu::Settings));
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.menu_rows[0].1);
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.general_fields[0].next);
    click(&mut app, &screen, screen.accept);
    assert_eq!(app.language(), Language::Spanish);
    assert_eq!(settings().preferences.language, Language::Spanish);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Archivo  Configuración"));
    assert!(screen_contains(&terminal, "Se guardó la configuración"));

    for code in [
        KeyCode::F(10),
        KeyCode::Right,
        KeyCode::Down,
        KeyCode::Enter,
    ] {
        key(&mut app, &screen, code, KeyModifiers::NONE);
    }
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Atajos de teclado"));
    key(&mut app, &screen, KeyCode::End, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Insertar un salto de línea"));
    click(&mut app, &screen, screen.cancel);
    assert!(matches!(app.overlay, Overlay::None));

    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::F(10), KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(
        app.overlay,
        Overlay::General(ref general) if general.preferences.language == Language::Spanish
    ));
    key(&mut app, &screen, KeyCode::Left, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.language(), Language::English);
    assert_eq!(fs::read_to_string(&language_file)?.trim(), "en-US");

    fs::write(&language_file, "unsupported")?;
    assert_eq!(settings().preferences.language, Language::English);
    Ok(())
}

fn menu_target(screen: &Screen, menu: Menu) -> ratatui::layout::Rect {
    screen
        .menu_buttons
        .iter()
        .find(|(item, _)| *item == menu)
        .map(|(_, area)| *area)
        .expect("menu is present")
}

fn screen_contains(terminal: &Terminal<TestBackend>, text: &str) -> bool {
    let buffer = terminal.backend().buffer();
    buffer
        .content
        .chunks(usize::from(buffer.area.width))
        .any(|row| {
            row.iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
                .contains(text)
        })
}

fn active_selection(app: &App) -> Option<&str> {
    app.active_tab()?.document.buffer.selected_text()
}

fn render(terminal: &mut Terminal<TestBackend>, app: &mut App) -> Screen {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let height = terminal.size().expect("test terminal size").height;
    loop {
        app.update_syntax(true, height);
        if !app.syntax_busy() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "syntax worker timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    render_frame(terminal, app)
}

fn render_frame(terminal: &mut Terminal<TestBackend>, app: &mut App) -> Screen {
    let mut screen = Screen::default();
    terminal
        .draw(|frame| screen = ui::draw(frame, app, true))
        .expect("test backend renders");
    screen
}

fn key(app: &mut App, screen: &Screen, code: KeyCode, modifiers: KeyModifiers) {
    app.handle(Event::Key(KeyEvent::new(code, modifiers)), screen);
}

fn click(app: &mut App, screen: &Screen, area: ratatui::layout::Rect) {
    mouse(
        app,
        screen,
        MouseEventKind::Down(MouseButton::Left),
        area.as_position(),
    );
}

fn mouse(app: &mut App, screen: &Screen, kind: MouseEventKind, point: ratatui::layout::Position) {
    app.handle(
        Event::Mouse(MouseEvent {
            kind,
            column: point.x,
            row: point.y,
            modifiers: KeyModifiers::NONE,
        }),
        screen,
    );
}
