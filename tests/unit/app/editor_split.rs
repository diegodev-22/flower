//! Exercises split editor groups, their input targets, scrolling, and resizing.
//!
//! The tests also cover first-screen highlighting and edits that invalidate
//! a syntax result still being prepared.

use std::{
    fs, io, thread,
    time::{Duration, Instant},
};

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::{Position, Rect},
    style::Color,
};

use super::{
    App, DiscardAction, Overlay, click, key, mouse, render, render_frame, screen_contains,
};
use crate::app::EditorSide;

#[test]
fn splits_documents_and_routes_edits_to_the_focused_group() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let primary = folder.path().join("primary.rs");
    let secondary = folder.path().join("secondary.rs");
    fs::write(&primary, "primary source")?;
    fs::write(&secondary, "secondary source")?;

    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&primary);
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let button = screen.editor_split_button;
    assert!(
        !button.is_empty(),
        "the split button is visible for an open file"
    );
    assert_eq!(button.right(), screen.editor.right() - 1);
    assert_eq!(
        terminal.backend().buffer()[(button.x + 1, button.y)].symbol(),
        "◫"
    );

    click(&mut app, &screen, button);
    assert_eq!(app.split_active, Some(0));
    assert_eq!(app.editor_side, EditorSide::Secondary);
    app.open_startup_path(&secondary);
    assert_eq!(app.active, Some(0));
    assert_eq!(app.split_active, Some(1));

    let screen = render(&mut terminal, &mut app);
    let primary_tab = screen
        .tabs
        .iter()
        .find(|tab| tab.index == 0)
        .expect("primary tab is visible");
    click(&mut app, &screen, primary_tab.area);
    assert_eq!(app.active, Some(0));
    assert_eq!(app.split_active, Some(0));
    let secondary_tab = screen
        .tabs
        .iter()
        .find(|tab| tab.index == 1)
        .expect("secondary tab is visible");
    click(&mut app, &screen, secondary_tab.area);
    assert_eq!(app.active, Some(0));
    assert_eq!(app.split_active, Some(1));

    let screen = render(&mut terminal, &mut app);
    assert_eq!(screen.editor_views.len(), 2);
    let primary_view = *screen
        .editor_view(EditorSide::Primary)
        .expect("primary view is rendered");
    let secondary_view = *screen
        .editor_view(EditorSide::Secondary)
        .expect("secondary view is rendered");
    assert!(row_text(&terminal, primary_view.text).contains("primary source"));
    assert!(row_text(&terminal, secondary_view.text).contains("secondary source"));

    click(&mut app, &screen, primary_view.text);
    assert_eq!(app.editor_side, EditorSide::Primary);
    key(&mut app, &screen, KeyCode::Char('P'), KeyModifiers::NONE);
    click(&mut app, &screen, secondary_view.text);
    assert_eq!(app.editor_side, EditorSide::Secondary);
    key(&mut app, &screen, KeyCode::Char('S'), KeyModifiers::NONE);
    assert_eq!(
        app.tabs[0].text().unwrap().document.buffer.as_str(),
        "Pprimary source",
        "typing in the primary view edits its selected document"
    );
    assert_eq!(
        app.tabs[1].text().unwrap().document.buffer.as_str(),
        "Ssecondary source",
        "typing in the secondary view edits its selected document"
    );
    key(&mut app, &screen, KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert!(matches!(
        app.overlay,
        Overlay::ConfirmDiscard(DiscardAction::CloseTab(1))
    ));
    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(
        app.tabs[1].text().unwrap().document.buffer.as_str(),
        "Ssecondary source"
    );
    assert_eq!(app.split_active, Some(1));

    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.editor_split_button);
    assert_eq!(app.split_active, None);
    assert_eq!(app.editor_side, EditorSide::Primary);
    assert_eq!(app.active_tab_index(), Some(0));
    Ok(())
}

#[test]
fn resizes_and_scrolls_split_views_and_collapses_safely_on_narrow_terminals() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let primary = folder.path().join("primary.txt");
    let secondary = folder.path().join("secondary.txt");
    fs::write(&primary, "primary\n".repeat(100))?;
    fs::write(&secondary, "secondary\n".repeat(100))?;

    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&primary);
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.editor_split_button);
    app.open_startup_path(&secondary);
    let screen = render(&mut terminal, &mut app);
    assert_eq!(screen.editor_views.len(), 2);
    let divider = screen.editor_split_divider;
    assert_eq!(divider.height, screen.editor_views[0].area.height);

    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        divider.as_position(),
    );
    let hovered = render(&mut terminal, &mut app);
    assert_eq!(
        terminal.backend().buffer()[(divider.x, divider.y)].symbol(),
        "↔"
    );
    let primary_view = screen
        .editor_view(EditorSide::Primary)
        .expect("primary view is rendered");
    let target = Position::new(primary_view.area.x + 20, divider.y + 1);
    mouse(
        &mut app,
        &hovered,
        MouseEventKind::Down(MouseButton::Left),
        divider.as_position(),
    );
    mouse(
        &mut app,
        &hovered,
        MouseEventKind::Drag(MouseButton::Left),
        target,
    );
    mouse(
        &mut app,
        &hovered,
        MouseEventKind::Up(MouseButton::Left),
        target,
    );
    assert_eq!(app.editor_split_width, Some(20));
    let resized = render(&mut terminal, &mut app);
    assert_eq!(resized.editor_views[0].area.width, 20);

    let secondary_view = resized
        .editor_view(EditorSide::Secondary)
        .expect("secondary view is rendered");
    mouse(
        &mut app,
        &resized,
        MouseEventKind::ScrollDown,
        secondary_view.text.as_position(),
    );
    assert_eq!(app.tabs[0].text().unwrap().views[0].top, 0);
    assert!(
        app.tabs[1].text().unwrap().views[0].top > 0,
        "the secondary pane scrolls independently"
    );

    terminal.backend_mut().resize(20, 16);
    let narrow = render(&mut terminal, &mut app);
    assert_eq!(narrow.editor_views.len(), 1);
    assert!(narrow.editor_split_divider.is_empty());
    assert!(
        app.split_active.is_some(),
        "resizing keeps both groups open"
    );
    click(&mut app, &narrow, narrow.editor_split_button);
    assert_eq!(app.split_active, None);
    assert_eq!(app.editor_side, EditorSide::Primary);
    Ok(())
}

#[test]
fn shows_the_first_screen_with_colors_before_the_full_palette_is_ready() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("long.rs");
    fs::write(
        &path,
        format!(
            "{}let final_token = true;",
            "let value = \"text\";\n".repeat(400)
        ),
    )?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let height = 18;
    let mut terminal =
        Terminal::new(TestBackend::new(100, height)).expect("test backend initializes");
    let loading = render_frame(&mut terminal, &mut app);
    assert!(loading.editor_text.is_empty());
    assert!(!screen_contains(&terminal, "let value"));

    let deadline = Instant::now() + Duration::from_secs(10);
    while !app.update_syntax(true, height) {
        assert!(Instant::now() < deadline, "first syntax screen timed out");
        thread::sleep(Duration::from_millis(1));
    }
    assert!(app.syntax_busy(), "the full palette has not been published");
    assert!(
        !app.tabs[0]
            .text()
            .unwrap()
            .syntax
            .covers(usize::from(height))
    );

    let first = render_frame(&mut terminal, &mut app);
    assert!(!first.editor_text.is_empty());
    assert!(screen_contains(&terminal, "let value"));
    let keyword = Color::Rgb(209, 170, 250);
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[first.editor_text.as_position()].fg, keyword);
    assert_eq!(
        buffer[(first.editor_text.x, first.editor_text.bottom() - 1)].fg,
        keyword
    );

    let ready = render(&mut terminal, &mut app);
    click(&mut app, &ready, ready.editor_split_button);
    app.editor_split_width = Some(18);
    let split = render_frame(&mut terminal, &mut app);
    let primary = split
        .editor_view(EditorSide::Primary)
        .expect("primary view")
        .text;
    let secondary = split
        .editor_view(EditorSide::Secondary)
        .expect("secondary view")
        .text;
    assert_eq!(
        terminal.backend().buffer()[primary.as_position()].fg,
        keyword
    );
    assert_eq!(
        terminal.backend().buffer()[secondary.as_position()].fg,
        keyword
    );
    let views = &app.tabs[0].text().unwrap().views;
    assert!(views[0].viewport.row_count > views[1].viewport.row_count);

    key(&mut app, &split, KeyCode::End, KeyModifiers::CONTROL);
    let end = render_frame(&mut terminal, &mut app);
    let first_column = end.editor_text.x;
    let last_row = end.editor_text.bottom() - 1;
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(first_column, last_row)].symbol(), "l");
    assert_eq!(buffer[(first_column, last_row)].fg, keyword);
    assert!(screen_contains(&terminal, "final_token"));
    assert_eq!(app.tabs[0].text().unwrap().views[0].top, 0);
    assert!(!app.syntax_busy());
    Ok(())
}

#[test]
fn discards_highlighting_for_a_revision_edited_during_the_initial_load() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("edited.rs");
    fs::write(
        &path,
        format!("let value = true;\n{}", "let other = false;\n".repeat(40)),
    )?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(80, 12)).expect("test backend initializes");
    app.update_syntax(true, 12);
    assert!(app.syntax_busy());
    let loading = render_frame(&mut terminal, &mut app);
    assert!(loading.editor_text.is_empty());

    key(&mut app, &loading, KeyCode::Char('/'), KeyModifiers::NONE);
    key(&mut app, &loading, KeyCode::Char('/'), KeyModifiers::NONE);
    let ready = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "//let value = true;"));
    assert_eq!(
        terminal.backend().buffer()[ready.editor_text.as_position()].fg,
        Color::Rgb(201, 201, 201)
    );
    Ok(())
}

fn row_text(terminal: &Terminal<TestBackend>, area: Rect) -> String {
    (area.y..area.bottom())
        .map(|y| {
            (area.left()..area.right())
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}
