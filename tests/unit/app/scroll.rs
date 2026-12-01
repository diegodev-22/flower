//! Verifies wheel and thumb movement through the rendered scrollbar targets.

use std::{fs, io};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{Terminal, backend::TestBackend, layout::Position};

use crate::{app::shortcut_count, ui::ScrollTarget};

use super::{App, Overlay, Screen, Settings, key, render};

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
    drag_to_end(&mut app, &screen, screen.editor_scroll);
    let tab = app.active_tab().expect("file is still open");
    assert_eq!(tab.top, 101 - usize::from(screen.editor_text.height));
    assert_eq!(tab.document.buffer.position(), (0, 0));
    let screen = render(&mut terminal, &mut app);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::ScrollUp,
        screen.editor_scroll.thumb.as_position(),
    );
    assert_eq!(
        app.active_tab().expect("file is open").top,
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
    assert_eq!(app.active_tab().expect("file is open").top, 0);

    let screen = render(&mut terminal, &mut app);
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
    assert!(matches!(app.overlay, Overlay::Shortcuts { top } if top == last));
    let screen = render(&mut terminal, &mut app);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::ScrollUp,
        screen.shortcut_scroll.thumb.as_position(),
    );
    assert!(matches!(app.overlay, Overlay::Shortcuts { top } if top == last - 3));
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

fn mouse(app: &mut App, screen: &Screen, kind: MouseEventKind, point: Position) {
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
