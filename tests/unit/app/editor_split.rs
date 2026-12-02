//! Exercises split editor groups, their input targets, scrolling, and resizing.

use std::{fs, io};

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::{Position, Rect},
};

use super::{App, DiscardAction, Overlay, click, key, mouse, render};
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
        app.tabs[0].document.buffer.as_str(),
        "Pprimary source",
        "typing in the primary view edits its selected document"
    );
    assert_eq!(
        app.tabs[1].document.buffer.as_str(),
        "Ssecondary source",
        "typing in the secondary view edits its selected document"
    );
    key(&mut app, &screen, KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert!(matches!(
        app.overlay,
        Overlay::ConfirmDiscard(DiscardAction::CloseTab(1))
    ));
    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(app.tabs[1].document.buffer.as_str(), "Ssecondary source");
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
    assert_eq!(app.tabs[0].top, 0);
    assert!(
        app.tabs[1].top > 0,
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
