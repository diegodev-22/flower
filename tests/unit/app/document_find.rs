//! Exercises document search through workbench input, drawing, and disk refresh.

use std::{
    fs, io, thread,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseEventKind};
use ratatui::{
    Terminal,
    backend::{Backend, TestBackend},
    layout::Position,
    style::Color,
};

use crate::app::{EditorSide, FindAction};

use super::{
    App, Overlay, Screen, Settings, active_selection, click, key, mouse, render, screen_contains,
};

#[test]
fn searches_unsaved_text_and_navigates_unicode_matches_in_the_active_pane() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let path = root.join("notes.txt");
    fs::write(&path, "CAFÉ café caféine\ncafé\n")?;
    let mut app = App::start(
        root.to_path_buf(),
        Settings::at(root.join("config"), root.join("state")),
        Some(&path),
    );
    let mut terminal = Terminal::new(TestBackend::new(110, 24)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::End, KeyModifiers::CONTROL);
    app.handle(Event::Paste("café\n".into()), &screen);
    click(&mut app, &screen, screen.editor_split_button);
    assert!(app.editor_side == EditorSide::Secondary);
    key(&mut app, &screen, KeyCode::Char('f'), KeyModifiers::CONTROL);
    let screen = render(&mut terminal, &mut app);
    let pane = screen
        .editor_view(EditorSide::Secondary)
        .expect("secondary editor");
    assert!(!screen.find_popup.is_empty());
    assert_eq!(screen.find_popup.right(), pane.area.right());
    assert_eq!(screen.find_popup.y, pane.area.y);
    assert!(pane.area.contains(screen.find_popup.as_position()));
    assert_eq!(pane.text.y, pane.area.y);
    assert_ne!(
        terminal.backend().buffer()[(pane.text.x, pane.text.y)].symbol(),
        " ",
        "source text remains visible beside the floating search popup"
    );
    assert!(screen_contains(&terminal, "Find"));
    assert_eq!(
        terminal.backend_mut().get_cursor_position(),
        Ok(screen.find_input.as_position())
    );
    assert!(!app.search.open);

    app.handle(Event::Paste("café".into()), &screen);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "1 / 5"));
    assert_eq!(active_selection(&app), Some("CAFÉ"));
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::SHIFT);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "5 / 5"));
    assert_eq!(active_selection(&app), Some("café"));
    key(&mut app, &screen, KeyCode::Char('w'), KeyModifiers::ALT);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "1 / 4"));
    let (.., case) = screen
        .find_buttons
        .iter()
        .find(|(action, _)| *action == FindAction::MatchCase)
        .expect("case button");
    click(&mut app, &screen, *case);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "1 / 3"));
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "2 / 3"));

    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    assert!(matches!(app.overlay, Overlay::None));
    assert_eq!(active_selection(&app), Some("café"));
    assert_eq!(fs::read_to_string(path)?, "CAFÉ café caféine\ncafé\n");
    Ok(())
}

#[test]
fn cancels_stale_work_when_the_query_and_disk_text_change() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let path = root.join("long.txt");
    let prefix = "old occurrence\n".repeat(6_000);
    fs::write(&path, format!("{prefix}wanted\n"))?;
    let mut app = App::start(
        root.to_path_buf(),
        Settings::at(root.join("config"), root.join("state")),
        Some(&path),
    );
    let screen = Screen::default();
    key(&mut app, &screen, KeyCode::Char('f'), KeyModifiers::CONTROL);
    app.handle(Event::Paste("old".into()), &screen);
    app.poll_document_find(app.document_find_deadline().expect("query is debounced"));
    key(&mut app, &screen, KeyCode::Char('f'), KeyModifiers::CONTROL);
    app.handle(Event::Paste("wanted".into()), &screen);
    finish_find(&mut app);
    assert_eq!(active_selection(&app), Some("wanted"));
    assert!(matches!(&app.overlay, Overlay::Find(find) if find.count() == 1));

    fs::write(&path, format!("wanted wanted\n{prefix}"))?;
    app.refresh();
    finish_find(&mut app);
    assert_eq!(active_selection(&app), Some("wanted"));
    assert!(matches!(&app.overlay, Overlay::Find(find) if find.count() == 2));
    Ok(())
}

#[test]
fn highlights_the_current_match_and_keeps_find_open_while_scrolling() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let path = root.join("long.txt");
    fs::write(&path, "needle\n".repeat(100))?;
    let mut app = App::start(
        root.to_path_buf(),
        Settings::at(root.join("config"), root.join("state")),
        Some(&path),
    );
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Char('f'), KeyModifiers::CONTROL);
    app.handle(Event::Paste("needle".into()), &screen);

    let screen = render(&mut terminal, &mut app);
    let view = screen
        .editor_view(EditorSide::Primary)
        .expect("primary editor");
    for column in view.text.x..view.text.x + "needle".len() as u16 {
        let selected = &terminal.backend().buffer()[(column, view.text.y)];
        assert_eq!(selected.bg, Color::Rgb(118, 118, 118));
        assert_eq!(selected.fg, Color::White);
    }
    assert!(matches!(&app.overlay, Overlay::Find(find) if find.count() == 100));

    mouse(
        &mut app,
        &screen,
        MouseEventKind::ScrollDown,
        Position::new(view.text.x, view.text.y),
    );
    assert!(matches!(&app.overlay, Overlay::Find(_)));
    assert_eq!(app.active_text().expect("document is open").views[0].top, 3);
    assert_eq!(active_selection(&app), Some("needle"));
    Ok(())
}

fn finish_find(app: &mut App) {
    let timeout = Instant::now() + Duration::from_secs(5);
    while matches!(&app.overlay, Overlay::Find(find) if find.pending()) {
        app.poll_document_find(app.document_find_deadline().unwrap_or_else(Instant::now));
        assert!(Instant::now() < timeout, "document search worker timed out");
        thread::sleep(Duration::from_millis(1));
    }
}
