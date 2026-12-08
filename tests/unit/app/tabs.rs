//! Exercises tab hit targets, close commands, and the workbench path display.
//!
//! Closing or switching tabs must preserve the correct active path and keep
//! unsaved text available until the user agrees to discard it.

use std::{fs, io, path::Path};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::{
    Terminal, backend::TestBackend, layout::Rect, style::Color, symbols::scrollbar::DOUBLE_VERTICAL,
};

use crate::editor::text::display_width;

use super::{
    App, Command, DiscardAction, Menu, MenuItem, Overlay, Screen, Settings, click, key,
    menu_target, render, screen_contains,
};

#[test]
fn editor_scrollbar_tracks_wheel_and_caret_and_disappears_when_the_file_fits() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("long.txt");
    fs::write(&path, "line\n".repeat(79) + "last line")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(90, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    assert!(screen.editor_scroll.track.is_empty());
    hover(&mut app, &screen, screen.editor_text);
    let screen = render(&mut terminal, &mut app);
    let x = screen.editor_text.right();
    let y = screen.editor_text.y;
    let bottom = screen.editor_text.bottom() - 1;
    let buffer = terminal.backend().buffer();
    assert_eq!(x + 2, screen.editor.right() - 1);
    assert_eq!(buffer[(x, y)].symbol(), DOUBLE_VERTICAL.thumb);
    assert_eq!(buffer[(x, bottom)].symbol(), DOUBLE_VERTICAL.track);
    assert_eq!(buffer[(x, y)].bg, Color::Rgb(18, 18, 18));
    assert_eq!(buffer[(x, bottom)].bg, Color::Rgb(18, 18, 18));
    assert_eq!(buffer[(x + 1, y)].symbol(), " ");

    for _ in 0..4 {
        app.handle(
            Event::Mouse(MouseEvent {
                kind: MouseEventKind::ScrollDown,
                column: x,
                row: y,
                modifiers: KeyModifiers::NONE,
            }),
            &screen,
        );
    }
    let screen = render(&mut terminal, &mut app);
    assert_eq!(
        terminal.backend().buffer()[(x, y)].symbol(),
        DOUBLE_VERTICAL.track
    );

    key(&mut app, &screen, KeyCode::End, KeyModifiers::CONTROL);
    let screen = render(&mut terminal, &mut app);
    assert_eq!(terminal.backend().buffer()[(x, bottom)].symbol(), " ");
    hover(&mut app, &screen, screen.editor_text);
    render(&mut terminal, &mut app);
    assert_eq!(
        terminal.backend().buffer()[(x, bottom)].symbol(),
        DOUBLE_VERTICAL.thumb
    );

    terminal.backend_mut().resize(90, 88);
    let resized = render(&mut terminal, &mut app);
    assert!(resized.editor_scroll.track.is_empty());
    assert_eq!(terminal.backend().buffer()[(x, y)].symbol(), " ");
    assert_eq!(
        app.active_text().expect("the long file is open").views[0].top,
        0
    );
    Ok(())
}

#[test]
fn closes_tabs_by_mouse_and_keyboard_and_tracks_the_current_path() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let project = cwd.join("Sample Project");
    fs::create_dir_all(project.join("nested"))?;
    for file in ["first.txt", "nested/second.txt", "third.txt"] {
        fs::write(project.join(file), file)?;
    }
    let settings = || Settings::at(cwd.join("config"), cwd.join("state"));
    App::start(cwd.to_path_buf(), settings(), Some(&project));
    let mut app = App::start(cwd.to_path_buf(), settings(), None);
    let mut terminal = Terminal::new(TestBackend::new(110, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    assert_eq!(screen.topbar, Rect::new(0, 0, 110, 3));
    assert_eq!(screen.menu_buttons[0].1.y, screen.topbar.y + 1);
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(screen.topbar.x, screen.topbar.y)].symbol(), "┌");
    assert_eq!(
        buffer[(screen.topbar.right() - 1, screen.topbar.y)].symbol(),
        "┐"
    );
    assert!(!screen.pane_divider.intersects(screen.topbar));
    assert!(
        screen
            .panel_divider_at(ratatui::layout::Position::new(
                screen.topbar.x,
                screen.topbar.y + 1,
            ))
            .is_none()
    );
    let header = (screen.topbar.x + 1..screen.topbar.right() - 1)
        .map(|column| terminal.backend().buffer()[(column, screen.topbar.y + 1)].symbol())
        .collect::<String>();
    assert!(header.starts_with(" File  Settings "));
    assert!(header.ends_with(" Flower "));
    assert!(!header.contains("Terminal Editor"));
    assert!(footer(&terminal).contains("Sample Project"));
    assert!(!footer(&terminal).contains("reopened"));

    open_file(&mut app, "first.txt");
    open_file(&mut app, "nested/second.txt");
    open_file(&mut app, "third.txt");
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.tabs[1].area);
    let screen = render(&mut terminal, &mut app);
    let current = |file: &str| project.join(file).canonicalize();
    assert_eq!(
        app.current_path(),
        Some(current("nested/second.txt")?.as_path())
    );
    let expected = Path::new("nested").join("second.txt");
    assert!(footer(&terminal).contains(expected.to_str().expect("Unicode path")));
    assert!(!footer(&terminal).contains(r"\\?\"));

    let background = screen.tabs[0].area;
    assert!(screen.tabs[0].close.is_empty());
    hover(&mut app, &screen, background);
    let screen = render(&mut terminal, &mut app);
    let button = screen.tabs[0].close;
    let buffer = terminal.backend().buffer();
    let button_background = buffer[(button.x, button.y)].bg;
    assert_eq!(buffer[(button.x + 1, button.y)].symbol(), "×");
    assert_ne!(button_background, buffer[(background.x, background.y)].bg);
    assert_eq!(buffer[(button.right() - 1, button.y)].bg, button_background);

    hover(&mut app, &screen, button);
    let screen = render(&mut terminal, &mut app);
    assert_ne!(
        terminal.backend().buffer()[(button.x, button.y)].bg,
        button_background
    );
    click(&mut app, &screen, button);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(
        app.current_path(),
        Some(current("nested/second.txt")?.as_path())
    );

    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert_eq!(app.current_path(), Some(current("third.txt")?.as_path()));
    let screen = render(&mut terminal, &mut app);
    key(
        &mut app,
        &screen,
        KeyCode::F(4),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(app.tabs.is_empty());
    assert_eq!(app.current_path(), Some(project.canonicalize()?.as_path()));
    render(&mut terminal, &mut app);
    assert!(footer(&terminal).contains("Sample Project"));
    Ok(())
}

#[test]
fn shortens_long_status_paths_without_changing_the_open_path() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder
        .path()
        .join("a-parent-directory-name-that-is-long")
        .join("another-parent-directory-name-that-is-long")
        .join("visible-file.rs");
    fs::create_dir_all(path.parent().expect("file has a parent"))?;
    fs::write(&path, "fn main() {}")?;
    let expected = path.canonicalize()?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(120, 20)).expect("test backend initializes");

    render(&mut terminal, &mut app);

    let status = footer(&terminal);
    let position_start = status.rfind("Rust").expect("file details are displayed");
    let shown_path = status[..position_start].trim_end();
    assert!(shown_path.starts_with('…'));
    assert!(shown_path.ends_with("visible-file.rs"));
    assert!(
        display_width(shown_path) <= 40,
        "displayed path should fit in one third: {shown_path}"
    );
    assert_eq!(app.current_path(), Some(expected.as_path()));
    Ok(())
}

#[test]
fn keeps_unsaved_edits_until_the_user_confirms_closing() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    fs::write(cwd.join("dirty.txt"), "original")?;
    fs::write(cwd.join("clean.txt"), "clean")?;
    let mut app = App::new(cwd.to_path_buf());
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    open_file(&mut app, "dirty.txt");
    app.handle(Event::Paste(String::from("unsaved ")), &Screen::default());
    open_file(&mut app, "clean.txt");

    let screen = render(&mut terminal, &mut app);
    hover(&mut app, &screen, screen.tabs[0].area);
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.tabs[0].close);
    assert!(matches!(
        app.overlay,
        Overlay::ConfirmDiscard(DiscardAction::CloseTab(0))
    ));
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(
        &terminal,
        "Close dirty.txt and discard unsaved changes?"
    ));
    click(&mut app, &screen, screen.cancel);
    assert_eq!(
        app.tabs[0].text().unwrap().document.buffer.as_str(),
        "unsaved original"
    );
    assert_eq!(app.active, Some(1));

    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, menu_target(&screen, Menu::File));
    let screen = render(&mut terminal, &mut app);
    let (_, close_all) = screen
        .menu_rows
        .iter()
        .find(|(item, _)| *item == MenuItem::File(Command::CloseAllTabs))
        .expect("Close All Tabs is available from the File menu");
    click(&mut app, &screen, *close_all);
    assert!(matches!(
        app.overlay,
        Overlay::ConfirmDiscard(DiscardAction::CloseAllTabs)
    ));
    assert_eq!(app.tabs.len(), 2);
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.accept);
    assert!(app.tabs.is_empty());
    assert!(app.active.is_none());
    assert!(!app.should_exit);
    assert_eq!(fs::read_to_string(cwd.join("dirty.txt"))?, "original");
    Ok(())
}

fn open_file(app: &mut App, path: &str) {
    let screen = Screen::default();
    key(app, &screen, KeyCode::Char('o'), KeyModifiers::CONTROL);
    app.handle(Event::Paste(path.to_owned()), &screen);
    key(app, &screen, KeyCode::Enter, KeyModifiers::NONE);
}

fn hover(app: &mut App, screen: &Screen, area: Rect) {
    assert!(app.handle(
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: area.x,
            row: area.y,
            modifiers: KeyModifiers::NONE,
        }),
        screen,
    ));
}

fn footer(terminal: &Terminal<TestBackend>) -> String {
    let buffer = terminal.backend().buffer();
    (0..buffer.area.width)
        .map(|column| buffer[(column, buffer.area.bottom() - 1)].symbol())
        .collect()
}
