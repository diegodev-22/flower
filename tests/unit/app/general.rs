//! Checks General settings through their input, rendering, and storage paths.

use std::{fs, io};

use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::{
    Terminal,
    backend::TestBackend,
    style::{Color, Modifier},
};

use crate::{
    app::GeneralField,
    settings::{BorderColor, Preferences},
};

use super::{App, Language, Screen, Settings, click, key, render, screen_contains};

#[test]
fn chooses_border_colors_and_inherits_the_terminal_background() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let project = cwd.join("project");
    fs::create_dir(&project)?;
    fs::write(project.join("file.txt"), "plain text")?;
    let settings = || Settings::at(cwd.join("config"), cwd.join("state"));
    let mut app = App::start(cwd.to_path_buf(), settings(), Some(&project));
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.explorer_rows);
    let screen = render(&mut terminal, &mut app);
    let buffer = terminal.backend().buffer();
    for (x, y) in [
        (0, 0),
        (screen.explorer_rows.x, screen.explorer_rows.y),
        (screen.editor_text.x, screen.editor_text.y),
        (screen.editor_text.x, screen.editor_text.bottom() - 1),
        (0, buffer.area.bottom() - 1),
    ] {
        assert_eq!(buffer[(x, y)].bg, Color::Reset, "cell at {x},{y}");
    }

    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);
    for label in ["Border color", "Theme color", "System"] {
        assert!(screen_contains(&terminal, label));
    }
    key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Left, KeyModifiers::NONE);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Cyan"));
    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(app.settings.preferences.border_color, BorderColor::Gray);

    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);
    let color = screen
        .general_fields
        .iter()
        .find(|target| target.field == GeneralField::BorderColor)
        .expect("border selector is visible");
    click(&mut app, &screen, color.next);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Pink"));
    click(&mut app, &screen, screen.accept);
    assert_eq!(settings().preferences.border_color, BorderColor::Pink);
    let screen = render(&mut terminal, &mut app);
    let buffer = terminal.backend().buffer();
    let editor = &buffer[(screen.editor.x, screen.editor.y)];
    let explorer = &buffer[(screen.explorer.x, screen.explorer.y)];
    assert_eq!(editor.fg, Color::Rgb(244, 155, 204));
    assert_eq!(explorer.fg, editor.fg);
    assert!(explorer.modifier.contains(Modifier::DIM));
    assert!(!editor.modifier.contains(Modifier::DIM));
    Ok(())
}

#[test]
fn retries_an_unsaved_preference_without_losing_the_other_choice() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let config = folder.path().join("config");
    let border_file = config.join("border-color");
    fs::create_dir_all(&border_file)?;
    let load = || Settings::at(config.clone(), folder.path().join("state"));
    let mut settings = load();
    let preferences = Preferences {
        language: Language::Spanish,
        border_color: BorderColor::Blue,
    };

    assert!(settings.apply(preferences).is_err());
    assert_eq!(settings.preferences, preferences);
    assert_eq!(load().preferences.language, Language::Spanish);
    assert_eq!(load().preferences.border_color, BorderColor::Gray);

    fs::remove_dir(&border_file)?;
    settings.apply(preferences)?;
    assert_eq!(load().preferences, preferences);
    fs::write(border_file, "unknown")?;
    assert_eq!(load().preferences.language, Language::Spanish);
    assert_eq!(load().preferences.border_color, BorderColor::Gray);
    Ok(())
}

fn open_general(app: &mut App) {
    for code in [KeyCode::F(10), KeyCode::Right, KeyCode::Enter] {
        key(app, &Screen::default(), code, KeyModifiers::NONE);
    }
}
