//! Exercises shortcut editing through the settings dialog and workbench input.

use std::{fs, io};

use crossterm::event::{Event, KeyCode, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};

use crate::settings::shortcuts::binding;

use super::{App, MenuItem, Overlay, Screen, Settings, click, key, render, screen_contains};

#[test]
fn hides_the_idle_shortcut_editing_hint_in_spanish() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let config = root.join("config");
    fs::create_dir_all(&config)?;
    fs::write(config.join("language"), "es-ES")?;
    let mut app = App::start(
        root.to_path_buf(),
        Settings::at(config, root.join("state")),
        None,
    );
    let mut terminal = Terminal::new(TestBackend::new(112, 34)).expect("test backend initializes");

    app.choose_menu_item(MenuItem::Shortcuts);
    render(&mut terminal, &mut app);

    assert!(!screen_contains(
        &terminal,
        "Selecciona un atajo y pulsa Intro"
    ));
    Ok(())
}

#[test]
fn reports_conflicts_and_runs_the_saved_shortcut_after_reopening() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let path = root.join("note.txt");
    fs::write(&path, "original")?;
    let open = || {
        App::start(
            root.to_path_buf(),
            Settings::at(root.join("config"), root.join("state")),
            Some(&path),
        )
    };
    let mut app = open();
    let mut other = open();
    let mut terminal = Terminal::new(TestBackend::new(112, 34)).expect("test backend initializes");
    app.choose_menu_item(MenuItem::Shortcuts);
    let screen = show_binding(&mut terminal, &mut app, "command-save");
    let save = binding_target(&screen, "command-save").unwrap();
    click(&mut app, &screen, save);
    key(&mut app, &screen, KeyCode::Char('O'), KeyModifiers::CONTROL);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Already used by Open File"));
    assert!(screen_contains(&terminal, "Files and tabs"));
    key(&mut app, &screen, KeyCode::Char('A'), KeyModifiers::NONE);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "reserved"));
    assert!(!root.join("config/shortcuts.json").exists());
    key(&mut app, &screen, KeyCode::Char('K'), KeyModifiers::CONTROL);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Shortcut saved"));
    assert!(screen_contains(&terminal, "Ctrl+K"));
    assert!(other.sync_preferences(true));
    assert_eq!(other.settings.shortcuts.display("command-save"), "Ctrl+K");

    let mut reopened = open();
    let screen = render(&mut terminal, &mut reopened);
    reopened.handle(Event::Paste("new ".into()), &screen);
    key(
        &mut reopened,
        &screen,
        KeyCode::Char('s'),
        KeyModifiers::CONTROL,
    );
    assert_eq!(fs::read_to_string(&path)?, "original");
    key(
        &mut reopened,
        &screen,
        KeyCode::Char('k'),
        KeyModifiers::CONTROL,
    );
    assert_eq!(fs::read_to_string(&path)?, "new original");
    key(&mut reopened, &screen, KeyCode::F(10), KeyModifiers::NONE);
    render(&mut terminal, &mut reopened);
    assert!(screen_contains(&terminal, "Ctrl+K"));

    reopened.choose_menu_item(MenuItem::Shortcuts);
    let screen = show_binding(&mut terminal, &mut reopened, "command-save");
    click(
        &mut reopened,
        &screen,
        binding_target(&screen, "command-save").unwrap(),
    );
    key(&mut reopened, &screen, KeyCode::Esc, KeyModifiers::NONE);
    assert!(matches!(&reopened.overlay, Overlay::Shortcuts(editor) if !editor.capturing));
    key(&mut reopened, &screen, KeyCode::Delete, KeyModifiers::NONE);
    assert_eq!(open().settings.shortcuts.display("command-save"), "Ctrl+S");
    Ok(())
}

#[test]
fn rebinds_editor_input_without_changing_dialog_confirmation() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let path = root.join("note.txt");
    fs::write(&path, "text")?;
    let mut app = App::start(
        root.to_path_buf(),
        Settings::at(root.join("config"), root.join("state")),
        Some(&path),
    );
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("test backend initializes");

    app.choose_menu_item(MenuItem::Shortcuts);
    let screen = render(&mut terminal, &mut app);
    for code in [KeyCode::End, KeyCode::Enter, KeyCode::F(3), KeyCode::Esc] {
        key(&mut app, &screen, code, KeyModifiers::NONE);
    }
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.active_text().unwrap().document.buffer.as_str(), "text");
    key(&mut app, &screen, KeyCode::F(3), KeyModifiers::NONE);
    let buffer = &app.active_text().unwrap().document.buffer;
    assert_eq!(buffer.position(), (1, 0));
    assert!(buffer.as_str().ends_with("text"));

    app.choose_menu_item(MenuItem::General);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(app.overlay, Overlay::None));
    Ok(())
}

/// Scrolls through the real dialog until the requested action is on screen.
fn show_binding(terminal: &mut Terminal<TestBackend>, app: &mut App, label: &str) -> Screen {
    let mut screen = render(terminal, app);
    for _ in 0..crate::app::shortcut_count() {
        if binding_target(&screen, label).is_some() {
            return screen;
        }
        key(app, &screen, KeyCode::Down, KeyModifiers::NONE);
        screen = render(terminal, app);
    }
    panic!("shortcut not visible: {label}");
}

fn binding_target(screen: &Screen, label: &str) -> Option<ratatui::layout::Rect> {
    screen
        .shortcut_bindings
        .iter()
        .find_map(|&(row, area)| (binding(row)?.label == label).then_some(area))
}
