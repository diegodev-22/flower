//! Verifies scrollbar interaction and wrapped editor rows through the workbench.
//!
//! Tests use frame coordinates for pointer events, including over wrapped
//! text with wide characters where byte offsets and screen cells differ.

use std::{fs, io};

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::{
    Terminal,
    backend::{Backend, TestBackend},
    layout::Position,
};

use crate::{app::shortcut_count, settings::EditingOption, ui::ScrollTarget};

use super::{App, Overlay, Screen, Settings, key, mouse, render, screen_contains};

#[test]
fn scrollbars_drag_independently_in_editor_explorer_and_shortcuts() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let project = fixture.path().join("project");
    fs::create_dir(&project)?;
    let path = project.join("long.txt");
    fs::write(&path, "line\n".repeat(100))?;
    for index in 0..48 {
        fs::write(project.join(format!("item-{index:02}.txt")), "")?;
    }
    let settings = Settings::at(fixture.path().join("config"), fixture.path().join("state"));
    let mut app = App::start(project.clone(), settings, Some(&project));
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");

    let screen = render(&mut terminal, &mut app);
    assert!(screen.explorer_scroll.track.is_empty());
    assert!(screen.editor_scroll.track.is_empty());
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        screen.editor_text.as_position(),
    );
    let screen = render(&mut terminal, &mut app);
    drag_to_end(&mut app, &screen, screen.editor_scroll);
    let tab = app.active_text().expect("file is still open");
    assert_eq!(
        tab.views[0].top,
        101 - usize::from(screen.editor_text.height)
    );
    assert_eq!(tab.document.buffer.position(), (0, 0));
    let screen = render(&mut terminal, &mut app);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::ScrollUp,
        screen.editor_scroll.thumb.as_position(),
    );
    assert_eq!(
        app.active_text().expect("file is open").views[0].top,
        98 - usize::from(screen.editor_text.height)
    );
    let screen = render(&mut terminal, &mut app);
    let bar = screen.editor_scroll;
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        bar.track.as_position(),
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Up(MouseButton::Left),
        bar.track.as_position(),
    );
    assert_eq!(app.active_text().expect("file is open").views[0].top, 0);

    let screen = render(&mut terminal, &mut app);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        screen.explorer_rows.as_position(),
    );
    let screen = render(&mut terminal, &mut app);
    assert!(screen.editor_scroll.track.is_empty());
    drag_to_end(&mut app, &screen, screen.explorer_scroll);
    let explorer = app.explorer.as_ref().expect("project is open");
    assert_eq!(explorer.top, 49 - usize::from(screen.explorer_rows.height));
    assert_eq!(explorer.selected, 0);
    let screen = render(&mut terminal, &mut app);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::ScrollUp,
        screen.explorer_scroll.thumb.as_position(),
    );
    assert_eq!(
        app.explorer.as_ref().expect("project is open").top,
        46 - usize::from(screen.explorer_rows.height),
    );

    for code in [
        KeyCode::F(10),
        KeyCode::Right,
        KeyCode::Down,
        KeyCode::Enter,
    ] {
        key(&mut app, &screen, code, KeyModifiers::NONE);
    }
    let screen = render(&mut terminal, &mut app);
    let last = shortcut_count() - usize::from(screen.shortcut_rows.height);
    drag_to_end(&mut app, &screen, screen.shortcut_scroll);
    assert!(matches!(&app.overlay, Overlay::Shortcuts(editor) if editor.top == last));
    let screen = render(&mut terminal, &mut app);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::ScrollUp,
        screen.shortcut_scroll.thumb.as_position(),
    );
    assert!(matches!(&app.overlay, Overlay::Shortcuts(editor) if editor.top == last - 3));
    Ok(())
}

#[test]
fn explorer_horizontal_bar_tracks_long_names_and_resizing() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let project = fixture.path().join("project");
    let config = fixture.path().join("config");
    let state = fixture.path().join("state");
    fs::create_dir_all(project.join("a-very-long-directory-name-ending-in-target"))?;
    let settings = || Settings::at(config.clone(), state.clone());
    let mut app = App::start(project.clone(), settings(), Some(&project));
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    assert!(!screen_contains(&terminal, "ending-in-target"));
    assert!(screen.explorer_horizontal.track.is_empty());
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        screen.explorer_rows.as_position(),
    );
    let screen = render(&mut terminal, &mut app);
    let bar = screen.explorer_horizontal;
    assert!(!bar.thumb.is_empty());
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(bar.thumb.x, bar.thumb.y)].symbol(), "━");
    assert_eq!(buffer[(bar.track.right() - 1, bar.track.y)].symbol(), "─");
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        bar.thumb.as_position(),
    );
    let end = Position::new(bar.track.right() + 1, bar.track.y);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Drag(MouseButton::Left),
        end,
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Up(MouseButton::Left),
        end,
    );
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "ending-in-target"));

    let divider = screen.pane_divider.as_position();
    let first = Position::new(divider.x, divider.y + 1);
    mouse(&mut app, &screen, MouseEventKind::Moved, first);
    let screen = render(&mut terminal, &mut app);
    assert!(screen.resize_pointer);
    assert_eq!(
        terminal.backend().buffer()[(first.x, first.y)].symbol(),
        "↔"
    );
    let next = Position::new(first.x, first.y + 1);
    mouse(&mut app, &screen, MouseEventKind::Moved, next);
    let screen = render(&mut terminal, &mut app);
    let buffer = terminal.backend().buffer();
    assert_ne!(buffer[(first.x, first.y)].symbol(), "↔");
    assert_eq!(buffer[(next.x, next.y)].symbol(), "↔");
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        Position::new(next.x - 1, next.y),
    );
    let screen = render(&mut terminal, &mut app);
    assert!(!screen.resize_pointer);
    assert_ne!(terminal.backend().buffer()[(next.x, next.y)].symbol(), "↔");

    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        divider,
    );
    let wider = Position::new(divider.x + 35, divider.y);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Drag(MouseButton::Left),
        wider,
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Up(MouseButton::Left),
        wider,
    );
    let resized = render(&mut terminal, &mut app);
    assert_eq!(resized.explorer.width, screen.explorer.width + 35);
    assert!(resized.explorer_horizontal.track.is_empty());
    assert_eq!(resized.explorer_left_limit, 0);
    assert!(screen_contains(
        &terminal,
        "a-very-long-directory-name-ending-in-target"
    ));
    assert_eq!(
        fs::read_to_string(state.join("explorer-width"))?,
        format!("{}\n", resized.explorer.width)
    );

    let mut reopened = App::start(project.clone(), settings(), Some(&project));
    let restored = render(&mut terminal, &mut reopened);
    assert_eq!(restored.explorer.width, resized.explorer.width);
    Ok(())
}

#[test]
fn wraps_visually_and_persists_turning_wrap_off() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let cwd = fixture.path();
    let path = cwd.join("long.txt");
    let source = format!("    {}tail\r\nsecond line", "a".repeat(62));
    fs::write(&path, &source)?;
    let settings = || Settings::at(cwd.join("config"), cwd.join("state"));
    let mut app = App::start(cwd.to_path_buf(), settings(), Some(&path));
    let mut terminal = Terminal::new(TestBackend::new(60, 14)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    assert!(
        app.settings
            .preferences
            .editing
            .enabled(EditingOption::WrapLines)
    );
    assert!(screen_contains(&terminal, "tail"));
    assert_eq!(
        app.active_text().expect("file is open").views[0]
            .viewport
            .row_count,
        4
    );
    let (x, y) = (screen.editor_text.x, screen.editor_text.y);
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(x + 4, y)].symbol(), "a");
    assert_eq!(buffer[(x, y + 1)].symbol(), "│");
    assert_eq!(buffer[(x + 4, y + 1)].symbol(), "a");
    assert_eq!(buffer[(x + 4, y + 2)].symbol(), "a");
    key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    let tab = app.active_text().expect("file is open");
    assert_eq!(
        tab.document.buffer.position(),
        (0, usize::from(screen.editor_text.width))
    );
    render(&mut terminal, &mut app);
    assert_eq!(
        terminal.backend_mut().get_cursor_position(),
        Ok(Position::new(x + 4, y + 1))
    );

    for code in [KeyCode::F(10), KeyCode::Right, KeyCode::Up, KeyCode::Enter] {
        key(&mut app, &screen, code, KeyModifiers::NONE);
    }
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Enabled"));
    let wrap_toggle = screen
        .editing_fields
        .iter()
        .find(|target| target.option == EditingOption::WrapLines)
        .expect("wrap selector is visible");
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        wrap_toggle.value.as_position(),
    );
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert!(
        !settings()
            .preferences
            .editing
            .enabled(EditingOption::WrapLines)
    );
    assert!(screen.editor_horizontal.track.is_empty());
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        screen.editor_text.as_position(),
    );
    let screen = render(&mut terminal, &mut app);
    assert!(!screen.editor_horizontal.thumb.is_empty());
    let bar = screen.editor_horizontal;
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        bar.thumb.as_position(),
    );
    let end = Position::new(bar.track.right() + 1, bar.track.y);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Drag(MouseButton::Left),
        end,
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Up(MouseButton::Left),
        end,
    );
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "tail"));
    let tab = app.active_text().expect("file is open");
    assert_eq!(tab.document.buffer.as_str(), source);
    assert!(!tab.document.is_dirty());
    assert_eq!(fs::read_to_string(path)?, source);
    Ok(())
}

#[test]
fn wrapped_rows_keep_wide_characters_and_mouse_coordinates_aligned() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let path = fixture.path().join("wide.txt");
    let mut app = App::new(fixture.path().to_path_buf());
    let mut terminal = Terminal::new(TestBackend::new(60, 14)).expect("test backend initializes");
    fs::write(&path, "short")?;
    app.open_startup_path(&path);
    let width = usize::from(render(&mut terminal, &mut app).editor_text.width);
    fs::write(&path, format!("\t  {}雪Z\r\nnext", "a".repeat(width - 7)))?;
    app.refresh();

    let screen = render(&mut terminal, &mut app);
    let point = Position::new(screen.editor_text.x + 6, screen.editor_text.y + 1);
    assert_eq!(
        terminal.backend().buffer()[(screen.editor_text.x, point.y)].symbol(),
        "│"
    );
    assert_eq!(
        terminal.backend().buffer()[(point.x - 1, point.y)].symbol(),
        " "
    );
    assert_eq!(
        terminal.backend().buffer()[(point.x, point.y)].symbol(),
        "雪"
    );
    assert_eq!(
        terminal.backend().buffer()[(point.x + 2, point.y)].symbol(),
        "Z"
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        Position::new(point.x - 4, point.y),
    );
    let buffer = &app.active_text().expect("file is open").document.buffer;
    assert_eq!(buffer.position(), (0, width - 1));
    render(&mut terminal, &mut app);
    assert_eq!(terminal.backend_mut().get_cursor_position(), Ok(point));
    key(&mut app, &screen, KeyCode::Right, KeyModifiers::SHIFT);
    let buffer = &app.active_text().expect("file is open").document.buffer;
    assert_eq!(buffer.selected_text(), Some("雪"));
    Ok(())
}

fn drag_to_end(app: &mut App, screen: &Screen, bar: ScrollTarget) {
    assert!(!bar.thumb.is_empty());
    mouse(
        app,
        screen,
        MouseEventKind::Down(MouseButton::Left),
        bar.thumb.as_position(),
    );
    let outside = Position::new(bar.track.x + 1, bar.track.bottom());
    mouse(
        app,
        screen,
        MouseEventKind::Drag(MouseButton::Left),
        outside,
    );
    mouse(app, screen, MouseEventKind::Up(MouseButton::Left), outside);
    mouse(
        app,
        screen,
        MouseEventKind::Drag(MouseButton::Left),
        bar.track.as_position(),
    );
}
