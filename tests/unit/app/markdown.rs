//! Exercises Markdown preview through the editor toolbar and keyboard input.
//!
//! Split panes follow the same Markdown content, including unsaved source edits
//! and clean reloads from disk.

use std::{fs, io};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::{Position, Rect},
    style::{Color, Modifier},
};

use super::{App, click, key, mouse, render, screen_contains};
use crate::app::EditorSide;
use crate::settings::Theme;

#[test]
fn toggles_between_markdown_source_and_formatted_read_only_text() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("README.MD");
    let source = concat!(
        "# Project title\n\n",
        "**Bold** _emphasis_ ~~removed~~ and [docs](https://example.invalid).\n\n",
        "- [x] Complete\n\n",
        "```rust\nlet x = 1;\n```\n\n",
        "| Name | Count |\n| --- | ---: |\n| Items | 3 |\n\n",
        "> Quoted paragraph\n\n",
        "<script>literal</script>\n",
    );
    fs::write(&path, source)?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(108, 30)).expect("test backend initializes");
    let raw = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "# Project title"));
    let button = raw.markdown_preview_button;
    assert_eq!(button.width, 3);
    assert_eq!(
        terminal.backend().buffer()[(button.x + 1, button.y)].symbol(),
        "⌕"
    );
    click(&mut app, &raw, button);

    let preview = render(&mut terminal, &mut app);
    assert_eq!(preview.markdown_preview_button, button);
    assert_eq!(
        terminal.backend().buffer()[button.as_position()].symbol(),
        "<"
    );
    assert!(
        preview.editor_text.is_empty(),
        "preview has no text editing target"
    );
    assert!(!screen_contains(&terminal, "# Project title"));
    for text in [
        "Markdown Preview",
        "Project title",
        "Bold emphasis removed and docs.",
        "[x] Complete",
        "let x = 1;",
        "│ Name  │ Count │",
        "│ Quoted paragraph",
        "<script>literal</script>",
    ] {
        assert!(screen_contains(&terminal, text), "missing {text:?}");
    }
    assert!(!screen_contains(&terminal, "https://example.invalid"));
    let rect = preview
        .editor_view(EditorSide::Primary)
        .expect("preview pane")
        .area;
    let paragraph = find_text(&terminal, rect, "Bold").expect("formatted paragraph is visible");
    let cells = terminal.backend().buffer();
    assert!(cells[paragraph].modifier.contains(Modifier::BOLD));
    assert!(
        cells[(paragraph.x + 5, paragraph.y)]
            .modifier
            .contains(Modifier::ITALIC)
    );
    assert!(
        cells[(paragraph.x + 14, paragraph.y)]
            .modifier
            .contains(Modifier::CROSSED_OUT)
    );
    let heading = find_text(&terminal, rect, "Project title").expect("heading is visible");
    assert_eq!(cells[heading].fg, Color::Rgb(139, 217, 232));
    app.settings.preferences.theme = Theme::Light;
    let preview = render(&mut terminal, &mut app);
    let cells = terminal.backend().buffer();
    assert_eq!(cells[heading].fg, Color::Rgb(12, 85, 100));
    assert_eq!(cells[heading].bg, Color::Rgb(245, 247, 250));

    key(&mut app, &preview, KeyCode::Char('x'), KeyModifiers::NONE);
    app.handle(Event::Paste("no edit".to_owned()), &preview);
    assert_eq!(
        app.active_text()
            .expect("Markdown is open")
            .document
            .buffer
            .as_str(),
        source
    );

    key(&mut app, &preview, KeyCode::F(9), KeyModifiers::NONE);
    let raw = render(&mut terminal, &mut app);
    assert!(!raw.editor_text.is_empty());
    assert!(screen_contains(&terminal, "# Project title"));
    Ok(())
}

#[test]
fn updates_a_split_preview_from_unsaved_edits_and_scrolls_both_ways() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("notes.markdown");
    let mut source = "# First heading\n\n".to_owned();
    for section in 1..=35 {
        source.push_str(&format!("## Section {section:02}\n\n\n\n"));
    }
    source.push_str("Last paragraph.");
    fs::write(&path, &source)?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(100, 18)).expect("test backend initializes");
    let raw = render(&mut terminal, &mut app);
    assert!(!raw.markdown_side_button.is_empty());
    click(&mut app, &raw, raw.markdown_side_button);
    let split = render(&mut terminal, &mut app);
    let source_view = split.editor_view(EditorSide::Primary).expect("source pane");
    let preview_view = split
        .editor_view(EditorSide::Secondary)
        .expect("preview pane");
    assert_eq!(app.tabs.len(), 1, "both panes display one open document");
    assert!(find_text(&terminal, source_view.area, "# First heading").is_some());
    assert!(find_text(&terminal, preview_view.area, "First heading").is_some());
    assert!(find_text(&terminal, preview_view.area, "# First heading").is_none());

    app.handle(Event::Paste("## Unsaved heading\n\n".to_owned()), &split);
    let split = render(&mut terminal, &mut app);
    let preview_view = split
        .editor_view(EditorSide::Secondary)
        .expect("preview pane");
    assert!(find_text(&terminal, preview_view.area, "Unsaved heading").is_some());
    assert_eq!(fs::read_to_string(&path)?, source);

    for _ in 0..4 {
        mouse(
            &mut app,
            &split,
            MouseEventKind::ScrollDown,
            source_view.text.as_position(),
        );
    }
    let split = render(&mut terminal, &mut app);
    assert_eq!(
        find_text(&terminal, preview_view.area, "Section 03").map(|p| p.y),
        Some(preview_view.area.y + 1)
    );
    let earlier = app.tabs[0].text().unwrap().views[0].top;
    mouse(
        &mut app,
        &split,
        MouseEventKind::ScrollDown,
        preview_view.area.as_position(),
    );
    let split = render(&mut terminal, &mut app);
    assert!(app.tabs[0].text().unwrap().views[0].top > earlier);
    let preview_view = split
        .editor_view(EditorSide::Secondary)
        .expect("preview pane");
    let bar = preview_view.scroll;
    assert!(!bar.track.is_empty());
    mouse(
        &mut app,
        &split,
        MouseEventKind::Down(MouseButton::Left),
        bar.thumb.as_position(),
    );
    let bottom = Position::new(bar.track.x, bar.track.bottom() - 1);
    mouse(
        &mut app,
        &split,
        MouseEventKind::Drag(MouseButton::Left),
        bottom,
    );
    mouse(
        &mut app,
        &split,
        MouseEventKind::Up(MouseButton::Left),
        bottom,
    );
    let scrolled = render(&mut terminal, &mut app);
    let right = scrolled
        .editor_view(EditorSide::Secondary)
        .expect("preview pane");
    assert!(find_text(&terminal, right.area, "Last paragraph.").is_some());
    assert!(find_text(&terminal, source_view.area, "Last paragraph.").is_some());
    key(&mut app, &scrolled, KeyCode::F(6), KeyModifiers::NONE);
    assert_eq!(app.editor_side, EditorSide::Secondary);
    key(&mut app, &scrolled, KeyCode::Home, KeyModifiers::NONE);
    let top = render(&mut terminal, &mut app);
    assert!(find_text(&terminal, right.area, "Unsaved heading").is_some());
    assert_eq!(app.tabs[0].text().unwrap().views[0].top, 0);
    key(&mut app, &top, KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert_eq!(app.tabs.len(), 1);
    assert!(!app.editor_is_preview(EditorSide::Secondary));
    assert!(app.tabs[0].is_dirty());
    Ok(())
}

#[test]
fn invalidates_cached_preview_when_an_open_file_is_replaced_on_disk() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("notes.md");
    fs::write(&path, "# First revision")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(80, 16)).expect("test backend initializes");
    let raw = render(&mut terminal, &mut app);
    key(&mut app, &raw, KeyCode::F(9), KeyModifiers::SHIFT);
    let split = render(&mut terminal, &mut app);

    fs::write(&path, "# Another revision")?;
    key(&mut app, &split, KeyCode::F(5), KeyModifiers::NONE);
    let updated = render(&mut terminal, &mut app);
    let preview = updated
        .editor_view(EditorSide::Secondary)
        .expect("preview pane");
    assert!(find_text(&terminal, preview.area, "Another revision").is_some());
    assert!(find_text(&terminal, preview.area, "First revision").is_none());
    Ok(())
}

fn find_text(terminal: &Terminal<TestBackend>, area: Rect, text: &str) -> Option<Position> {
    let buffer = terminal.backend().buffer();
    for y in area.top()..area.bottom() {
        let line: String = (area.left()..area.right())
            .map(|x| buffer[(x, y)].symbol())
            .collect();
        if let Some(byte) = line.find(text) {
            let column = crate::editor::text::display_width(&line[..byte]) as u16;
            return Some(Position::new(area.x + column, y));
        }
    }
    None
}
