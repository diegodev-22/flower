//! Exercises the Explorer's context menu through visible rows and input events.

use std::{fs, io};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::{Position, Rect},
    style::{Color, Modifier},
};

use super::{App, Overlay, Screen, Settings, click, key, mouse, render, screen_contains};
use crate::settings::{BorderColor, Theme};

#[test]
fn terminal_theme_uses_one_reversed_style_for_selected_explorer_rows() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("project");
    fs::create_dir_all(root.join("alpha"))?;
    fs::create_dir_all(root.join("beta"))?;
    let settings = Settings::at(temp.path().join("config"), temp.path().join("state"));
    let mut app = App::start(root.clone(), settings, Some(&root));
    app.settings.preferences.theme = Theme::Terminal;
    app.settings.preferences.border_color = BorderColor::Pink;
    let mut terminal = Terminal::new(TestBackend::new(110, 25)).expect("test backend initializes");

    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    let explorer = app.explorer.as_ref().expect("project tree exists");
    let selected = explorer.selected;
    let top = explorer.top;
    assert_eq!(
        explorer.rows[selected]
            .path
            .file_name()
            .and_then(|name| name.to_str()),
        Some("beta")
    );
    let selected_y = screen.explorer_rows.y + (selected - top) as u16;
    for x in screen.explorer_rows.left()..screen.explorer_rows.right() {
        let cell = &terminal.backend().buffer()[(x, selected_y)];
        assert_eq!(cell.fg, Color::Reset);
        assert_eq!(cell.bg, Color::Reset);
        assert!(cell.modifier.contains(Modifier::REVERSED));
    }

    app.settings.preferences.theme = Theme::Dark;
    let screen = render(&mut terminal, &mut app);
    let selected_y = screen.explorer_rows.y + (selected - top) as u16;
    let buffer = terminal.backend().buffer();
    let mut has_pink_icon = false;
    let mut has_white_name = false;
    for x in screen.explorer_rows.left()..screen.explorer_rows.right() {
        let cell = &buffer[(x, selected_y)];
        assert_eq!(cell.bg, Color::Rgb(118, 118, 118));
        has_pink_icon |= cell.fg == Color::Rgb(244, 155, 204);
        has_white_name |= cell.fg == Color::White;
    }
    assert!(has_pink_icon, "dark theme keeps the pink folder icon");
    assert!(has_white_name, "dark theme keeps its white selected name");
    Ok(())
}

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
        app.active_text().unwrap().document.buffer.as_str(),
        "unsaved"
    );
    assert!(app.active_tab().unwrap().is_dirty());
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
    assert!(app.active_tab().unwrap().is_dirty());
    Ok(())
}

#[test]
fn creation_previews_expand_the_destination_and_follow_the_sorted_row() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("project");
    let directory = root.join("docs");
    fs::create_dir_all(directory.join("earlier"))?;
    for index in 0..35 {
        fs::write(directory.join(format!("file-{index:02}.md")), "")?;
    }
    let settings = Settings::at(temp.path().join("config"), temp.path().join("state"));
    let mut app = App::start(root.clone(), settings, Some(&root));
    let mut terminal = Terminal::new(TestBackend::new(108, 18)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    open_menu(&mut app, &screen, "docs");
    let menu = render(&mut terminal, &mut app);
    click(&mut app, &menu, menu.explorer_actions[0].1);
    let prompt = render(&mut terminal, &mut app);
    assert!(tree_row(&terminal, prompt.explorer_rows, "├─New File").is_some());
    app.handle(Event::Paste("zz-draft.md".into()), &prompt);
    let prompt = render(&mut terminal, &mut app);
    let pending = tree_row(&terminal, prompt.explorer_rows, "└─zz-draft.md").unwrap();
    let previous = tree_row(&terminal, prompt.explorer_rows, "├─file-34.md").unwrap();
    assert_eq!(pending.y, previous.y + 1);
    assert!(
        terminal.backend().buffer()[pending]
            .modifier
            .contains(Modifier::ITALIC)
    );
    assert!(app.explorer.as_ref().unwrap().top > 0);
    assert!(!directory.join("zz-draft.md").exists());

    key(&mut app, &prompt, KeyCode::Char('a'), KeyModifiers::CONTROL);
    app.handle(Event::Paste("aa-draft.md".into()), &prompt);
    let prompt = render(&mut terminal, &mut app);
    let pending = tree_row(&terminal, prompt.explorer_rows, "├─aa-draft.md").unwrap();
    assert_eq!(pending.y, prompt.explorer_rows.y);
    assert!(tree_row(&terminal, prompt.explorer_rows, "zz-draft.md").is_none());
    key(&mut app, &prompt, KeyCode::Esc, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert!(tree_row(&terminal, screen.explorer_rows, "aa-draft.md").is_none());
    assert!(tree_row(&terminal, screen.explorer_rows, "docs").is_some());
    assert!(!directory.join("aa-draft.md").exists());

    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        screen.explorer_rows.as_position(),
    );
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.explorer_new_folder);
    let prompt = render(&mut terminal, &mut app);
    app.handle(Event::Paste("later-folder".into()), &prompt);
    let prompt = render(&mut terminal, &mut app);
    assert!(tree_row(&terminal, prompt.explorer_rows, "├─🗁 later-folder").is_some());
    assert!(!directory.join("later-folder").exists());
    key(&mut app, &prompt, KeyCode::Enter, KeyModifiers::NONE);
    assert!(directory.join("later-folder").is_dir());
    Ok(())
}

#[test]
fn branch_guides_stop_at_last_siblings_and_extend_to_a_pending_folder() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("project");
    let nested = root.join("only/last");
    fs::create_dir_all(&nested)?;
    fs::write(nested.join("nested.txt"), "")?;
    let settings = Settings::at(temp.path().join("config"), temp.path().join("state"));
    let mut app = App::start(root.clone(), settings, Some(&root));
    let mut terminal = Terminal::new(TestBackend::new(108, 18)).expect("test backend initializes");

    let screen = render(&mut terminal, &mut app);
    assert!(tree_row(&terminal, screen.explorer_rows, " └─🗁 only").is_some());
    assert!(tree_row(&terminal, screen.explorer_rows, "   └─🗁 last").is_none());
    key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert!(tree_row(&terminal, screen.explorer_rows, " └─🗁 only").is_some());
    assert!(tree_row(&terminal, screen.explorer_rows, "   └─🗁 last").is_some());
    assert!(tree_row(&terminal, screen.explorer_rows, "     └─nested.txt").is_some());

    key(&mut app, &screen, KeyCode::Up, KeyModifiers::NONE);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        screen.explorer_rows.as_position(),
    );
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.explorer_new_folder);
    let prompt = render(&mut terminal, &mut app);
    app.handle(Event::Paste("new-last".into()), &prompt);
    let prompt = render(&mut terminal, &mut app);
    assert!(tree_row(&terminal, prompt.explorer_rows, "   ├─🗁 last").is_some());
    assert!(tree_row(&terminal, prompt.explorer_rows, "   │ └─nested.txt").is_some());
    assert!(tree_row(&terminal, prompt.explorer_rows, "   └─🗁 new-last").is_some());
    key(&mut app, &prompt, KeyCode::Esc, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert!(tree_row(&terminal, screen.explorer_rows, "     └─nested.txt").is_some());
    Ok(())
}

fn tree_row(terminal: &Terminal<TestBackend>, area: Rect, text: &str) -> Option<Position> {
    let buffer = terminal.backend().buffer();
    (area.top()..area.bottom()).find_map(|y| {
        let row: String = (area.left()..area.right())
            .map(|x| buffer[(x, y)].symbol())
            .collect();
        row.contains(text).then(|| Position::new(area.x, y))
    })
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
