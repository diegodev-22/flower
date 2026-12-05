//! Exercises the Explorer's context menu through visible rows and input events.

use std::{fs, io};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::{Terminal, backend::TestBackend, layout::Position};

use super::{App, Overlay, Screen, Settings, click, key, mouse, render, screen_contains};

#[test]
fn right_click_creates_in_the_clicked_folder_and_renames_open_files_and_folders() -> io::Result<()>
{
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("project");
    let directory = root.join("docs");
    fs::create_dir_all(&directory)?;
    fs::write(directory.join("guide.txt"), "on disk")?;
    let settings = Settings::at(temp.path().join("config"), temp.path().join("state"));
    let mut app = App::start(root.clone(), settings, Some(&root));
    let mut terminal = Terminal::new(TestBackend::new(110, 25)).expect("test backend initializes");

    let screen = render(&mut terminal, &mut app);
    let position = open_menu(&mut app, &screen, "docs");
    let menu = render(&mut terminal, &mut app);
    assert_eq!(menu.explorer_actions.len(), 3);
    assert!(position.x == menu.explorer_actions[0].1.x - 1);
    assert!(screen_contains(&terminal, "New File"));
    click(&mut app, &menu, menu.explorer_actions[0].1);
    let prompt = render(&mut terminal, &mut app);
    app.handle(Event::Paste("new.md".into()), &prompt);
    key(&mut app, &prompt, KeyCode::Enter, KeyModifiers::NONE);
    assert!(directory.join("new.md").is_file());

    let screen = render(&mut terminal, &mut app);
    open_menu(&mut app, &screen, "new.md");
    let menu = render(&mut terminal, &mut app);
    assert_eq!(menu.explorer_actions.len(), 2);
    assert!(!screen_contains(&terminal, "New File"));
    click(&mut app, &menu, menu.explorer_actions[0].1);
    let prompt = render(&mut terminal, &mut app);
    app.handle(Event::Paste("guide.txt".into()), &prompt);
    key(&mut app, &prompt, KeyCode::Enter, KeyModifiers::NONE);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "already exists"));
    assert_eq!(fs::read_to_string(directory.join("guide.txt"))?, "on disk");
    assert!(directory.join("new.md").is_file());
    key(&mut app, &prompt, KeyCode::Char('a'), KeyModifiers::CONTROL);
    app.handle(Event::Paste("New.md".into()), &prompt);
    key(&mut app, &prompt, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.current_path().unwrap().file_name().unwrap(), "New.md");

    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::F(6), KeyModifiers::NONE);
    app.handle(Event::Paste("unsaved".into()), &screen);
    open_menu(&mut app, &screen, "docs");
    let menu = render(&mut terminal, &mut app);
    key(&mut app, &menu, KeyCode::Down, KeyModifiers::NONE);
    key(&mut app, &menu, KeyCode::Enter, KeyModifiers::NONE);
    let prompt = render(&mut terminal, &mut app);
    app.handle(Event::Paste("manual".into()), &prompt);
    key(&mut app, &prompt, KeyCode::Enter, KeyModifiers::NONE);
    let moved = root.join("manual/New.md");
    assert_eq!(app.current_path(), Some(moved.canonicalize()?.as_path()));
    assert_eq!(
        app.active_tab().unwrap().document.buffer.as_str(),
        "unsaved"
    );
    assert!(app.active_tab().unwrap().document.is_dirty());
    assert!(
        app.explorer
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .any(|entry| { entry.directory && entry.expanded && entry.path.ends_with("manual") })
    );
    assert!(!directory.exists());

    let screen = render(&mut terminal, &mut app);
    open_menu(&mut app, &screen, "manual");
    let menu = render(&mut terminal, &mut app);
    click(&mut app, &menu, menu.explorer_actions[2].1);
    let confirmation = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "and all its contents"));
    assert!(screen_contains(&terminal, "Unsaved changes"));
    click(&mut app, &confirmation, confirmation.cancel);
    assert!(matches!(app.overlay, Overlay::None));
    assert!(moved.is_file());
    assert!(app.active_tab().unwrap().document.is_dirty());
    Ok(())
}

fn open_menu(app: &mut App, screen: &Screen, name: &str) -> Position {
    let explorer = app.explorer.as_ref().expect("project tree exists");
    let row = explorer
        .rows
        .iter()
        .position(|entry| entry.path.file_name().is_some_and(|entry| entry == name))
        .expect("entry is in the expanded tree");
    let area = screen.explorer_rows;
    let position = Position::new(area.x + 1, area.y + (row - explorer.top) as u16);
    mouse(
        app,
        screen,
        MouseEventKind::Down(MouseButton::Right),
        position,
    );
    assert!(matches!(app.overlay, Overlay::ExplorerMenu { .. }));
    position
}
