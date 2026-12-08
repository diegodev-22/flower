//! Drives Explorer search through the toolbar, keyboard, and rendered results.

use std::{
    fs, io, thread,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseEventKind};
use ratatui::{
    Terminal,
    backend::{Backend, TestBackend},
    layout::Position,
    style::Modifier,
};

use crate::{app::SearchMode, settings::Theme};

use super::{App, Settings, active_selection, click, key, mouse, render, screen_contains};

#[test]
fn toolbar_finds_nested_paths_and_content_and_uses_both_themes() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("Project");
    let folder = root.join("docs/needle");
    fs::create_dir_all(&folder)?;
    let source = folder.join("needle-file.txt");
    fs::write(&source, "\u{feff}\t👩‍💻 needle match\r\nother line\r\n")?;
    fs::write(root.join(".gitignore"), "ignored/\n")?;
    fs::create_dir(root.join("ignored"))?;
    fs::write(root.join("ignored/needle.txt"), "needle")?;
    fs::write(root.join("binary.dat"), "needle\0binary")?;
    let mut app = App::start(root.clone(), settings(temp.path()), Some(&root));
    let mut terminal = Terminal::new(TestBackend::new(116, 28)).expect("test backend initializes");

    let screen = render(&mut terminal, &mut app);
    let header = Position::new(screen.explorer.x + 2, screen.explorer.y + 1);
    mouse(&mut app, &screen, MouseEventKind::Moved, header);
    let toolbar = render(&mut terminal, &mut app);
    assert_eq!(toolbar.explorer_search.right(), toolbar.explorer_new_file.x);
    assert_eq!(
        toolbar.explorer_new_file.right(),
        toolbar.explorer_new_folder.x
    );
    click(&mut app, &toolbar, toolbar.explorer_search);
    let dark = render(&mut terminal, &mut app);
    assert_eq!(dark.search_input.y, header.y + 1);
    let cell = terminal.backend().buffer()[dark.search_input.as_position()].clone();
    assert!(!cell.modifier.contains(Modifier::UNDERLINED));
    assert_eq!(
        terminal.backend_mut().get_cursor_position(),
        Ok(dark.search_input.as_position())
    );
    app.settings.preferences.theme = Theme::Light;
    let light = render(&mut terminal, &mut app);
    let light_cell = terminal.backend().buffer()[light.search_input.as_position()].clone();
    assert_ne!(cell.fg, light_cell.fg);
    assert_ne!(cell.bg, light_cell.bg);
    assert!(!light_cell.modifier.contains(Modifier::UNDERLINED));
    assert_eq!(
        terminal.backend_mut().get_cursor_position(),
        Ok(light.search_input.as_position())
    );

    key(&mut app, &light, KeyCode::Char('n'), KeyModifiers::NONE);
    app.handle(Event::Paste("eedle".into()), &light);
    finish_search(&mut app);
    assert_eq!(app.search.results.matches.len(), 3);
    let results = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "3 results"));
    assert!(screen_contains(&terminal, "needle match"));
    let mut text_row = results.search_results;
    text_row.y += 2;
    click(&mut app, &results, text_row);
    assert_eq!(app.current_path(), Some(source.canonicalize()?.as_path()));
    assert_eq!(active_selection(&app), Some("needle"));

    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Char('p'), KeyModifiers::CONTROL);
    finish_search(&mut app);
    assert!(app.search.options.mode == SearchMode::Paths);
    let results = render(&mut terminal, &mut app);
    key(&mut app, &results, KeyCode::Enter, KeyModifiers::NONE);
    assert!(!app.search.open);
    let entry = app.explorer.as_ref().unwrap().selected_entry().unwrap();
    assert_eq!(entry.path, folder.canonicalize()?);
    assert!(entry.expanded);
    Ok(())
}

#[test]
fn search_replaces_obsolete_work_and_honors_options_and_dirty_buffers() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("Project");
    fs::create_dir(&root)?;
    let source = root.join("sample.txt");
    fs::write(&source, "Disk copy")?;
    let mut app = App::start(root.clone(), settings(temp.path()), Some(&root));
    let mut terminal = Terminal::new(TestBackend::new(120, 24)).expect("test backend initializes");
    app.open_file(source.canonicalize()?)?;
    let screen = render(&mut terminal, &mut app);
    let ctrl = KeyModifiers::CONTROL;
    key(&mut app, &screen, KeyCode::Char('a'), ctrl);
    app.handle(Event::Paste("needle NEEDLE needlework".into()), &screen);
    key(
        &mut app,
        &screen,
        KeyCode::Char('F'),
        ctrl | KeyModifiers::SHIFT,
    );
    let screen = render(&mut terminal, &mut app);
    app.handle(Event::Paste("copy".into()), &screen);
    app.poll_project_search(app.search.deadline().unwrap());
    key(&mut app, &screen, KeyCode::Char('a'), ctrl);
    app.handle(Event::Paste("NEEDLE".into()), &screen);
    key(&mut app, &screen, KeyCode::Char('c'), KeyModifiers::ALT);
    key(&mut app, &screen, KeyCode::Char('w'), KeyModifiers::ALT);
    finish_search(&mut app);
    assert_eq!(app.search.results.matches.len(), 1);

    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Char('a'), ctrl);
    app.handle(Event::Paste("[".into()), &screen);
    key(&mut app, &screen, KeyCode::Char('r'), KeyModifiers::ALT);
    finish_search(&mut app);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Invalid regular expression"));
    key(&mut app, &screen, KeyCode::Char('a'), ctrl);
    app.handle(Event::Paste("NEE[A-Z]+".into()), &screen);
    finish_search(&mut app);
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(active_selection(&app), Some("NEEDLE"));
    assert_eq!(fs::read_to_string(source)?, "Disk copy");
    Ok(())
}

fn settings(folder: &std::path::Path) -> Settings {
    Settings::at(folder.join("config"), folder.join("state"))
}

fn finish_search(app: &mut App) {
    let timeout = Instant::now() + Duration::from_secs(5);
    while app.search.pending() {
        app.poll_project_search(app.search.deadline().unwrap_or_else(Instant::now));
        assert!(Instant::now() < timeout, "search worker timed out");
        thread::sleep(Duration::from_millis(1));
    }
}
