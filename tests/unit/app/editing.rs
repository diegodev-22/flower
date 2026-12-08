//! Exercises editor commands, preferences, and mouse selection through workbench input.
//!
//! The tests compare rendered controls, buffer contents, and persisted
//! preferences so a display-only change cannot silently rewrite a document.

use std::{fs, io};

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::{Terminal, backend::TestBackend, layout::Position, style::Color};

use crate::settings::EditingOption;

use super::{
    App, Command, Menu, MenuItem, Overlay, Screen, Settings, active_selection, click, key,
    menu_target, mouse, render, screen_contains,
};

#[test]
fn applies_and_restores_editing_options_without_changing_the_document() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let path = root.join("main.rs");
    let source = "fn main() {\n    run();\n}\n";
    fs::write(&path, source)?;
    let settings = || Settings::at(root.join("config"), root.join("state"));
    let mut app = App::start(root.to_path_buf(), settings(), Some(&path));
    let mut terminal = Terminal::new(TestBackend::new(80, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let (x, y) = (screen.editor_text.x, screen.editor_text.y);
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(x - 3, y)].symbol(), "1");
    assert_eq!(buffer[(x, y + 1)].symbol(), "│");

    let open_editing = |app: &mut App| {
        for code in [KeyCode::F(10), KeyCode::Right, KeyCode::Up, KeyCode::Enter] {
            key(app, &Screen::default(), code, KeyModifiers::NONE);
        }
    };
    open_editing(&mut app);
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char(' '), KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Disabled"));
    let buffer = terminal.backend().buffer();
    let modal_background = Color::Rgb(14, 14, 14);
    for target in &screen.editing_fields {
        let expected = if target.option == EditingOption::LineNumbers {
            Color::Rgb(118, 118, 118)
        } else {
            modal_background
        };
        for x in target.area.left()..target.area.right() {
            assert_eq!(
                buffer[(x, target.area.y)].bg,
                expected,
                "focused option has a visible selection background"
            );
        }
    }
    let line_numbers = screen
        .editing_fields
        .iter()
        .find(|target| target.option == EditingOption::LineNumbers)
        .expect("line number selector is visible");
    assert!(line_numbers.area.right() <= line_numbers.previous.left());
    assert!(line_numbers.previous.right() <= line_numbers.value.left());
    assert!(line_numbers.value.right() <= line_numbers.next.left());
    assert_eq!(
        buffer[(line_numbers.previous.x, line_numbers.previous.y)].bg,
        Color::Rgb(118, 118, 118)
    );
    assert_eq!(
        buffer[(line_numbers.value.x, line_numbers.value.y)].bg,
        Color::Rgb(118, 118, 118)
    );
    assert_eq!(
        buffer[(line_numbers.next.x, line_numbers.next.y)].bg,
        Color::Rgb(118, 118, 118)
    );
    click(&mut app, &screen, line_numbers.next);
    assert!(matches!(
        &app.overlay,
        Overlay::Editing(editing)
            if editing.preferences.editing.enabled(EditingOption::LineNumbers)
    ));
    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    assert!(
        app.settings
            .preferences
            .editing
            .enabled(EditingOption::LineNumbers)
    );
    assert!(
        settings()
            .preferences
            .editing
            .enabled(EditingOption::LineNumbers)
    );

    open_editing(&mut app);
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char(' '), KeyModifiers::NONE);
    let guides = screen
        .editing_fields
        .iter()
        .find(|target| target.option == EditingOption::IndentGuides)
        .expect("indentation guides selector is visible");
    click(&mut app, &screen, guides.value);
    key(&mut app, &screen, KeyCode::Tab, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char(' '), KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Disabled"));
    click(&mut app, &screen, screen.accept);
    let saved = settings().preferences.editing;
    assert!(saved.enabled(EditingOption::WrapLines));
    for option in [
        EditingOption::LineNumbers,
        EditingOption::IndentGuides,
        EditingOption::AutoCloseDelimiters,
    ] {
        assert!(!saved.enabled(option));
    }
    let screen = render(&mut terminal, &mut app);
    assert_eq!(screen.editor_text.x + 2, x);
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(screen.editor_text.x - 1, y)].symbol(), " ");
    assert_eq!(buffer[(screen.editor_text.x, y + 1)].symbol(), " ");
    let document = &app.active_text().expect("open source").document;
    assert_eq!(document.buffer.as_str(), source);
    assert!(!document.is_dirty());
    drop(app);

    let mut reopened = App::start(root.to_path_buf(), settings(), Some(&path));
    let screen = render(&mut terminal, &mut reopened);
    key(&mut reopened, &screen, KeyCode::End, KeyModifiers::CONTROL);
    key(
        &mut reopened,
        &screen,
        KeyCode::Char('('),
        KeyModifiers::NONE,
    );
    let open_source = |app: &App| {
        app.active_text()
            .expect("open source")
            .document
            .buffer
            .as_str()
            .to_owned()
    };
    assert_eq!(open_source(&reopened), format!("{source}("));
    for code in [KeyCode::Char(')'), KeyCode::Left, KeyCode::Backspace] {
        key(&mut reopened, &screen, code, KeyModifiers::NONE);
    }
    assert_eq!(open_source(&reopened), format!("{source})"));

    key(&mut reopened, &screen, KeyCode::Home, KeyModifiers::CONTROL);
    for code in [KeyCode::End, KeyCode::Enter, KeyCode::Char('}')] {
        key(&mut reopened, &screen, code, KeyModifiers::NONE);
    }
    assert!(open_source(&reopened).starts_with("fn main() {\n}\n"));
    Ok(())
}

#[test]
fn insert_key_toggles_and_displays_overwrite_mode_for_editable_files() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("main.txt");
    fs::write(&path, "abc")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(80, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);

    key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Insert, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char('x'), KeyModifiers::NONE);
    assert_eq!(
        app.active_text()
            .expect("open file")
            .document
            .buffer
            .as_str(),
        "axc"
    );

    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "OVR"));
    key(&mut app, &screen, KeyCode::Insert, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char('y'), KeyModifiers::NONE);
    assert_eq!(
        app.active_text()
            .expect("open file")
            .document
            .buffer
            .as_str(),
        "axyc"
    );

    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "INS"));
    Ok(())
}

#[test]
fn indents_rust_with_enter_tab_and_closing_braces() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("main.rs");
    fs::write(&path, "fn main() { }\r\n")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(80, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::End, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Left, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Left, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    let buffer = &app.active_text().expect("open file").document.buffer;
    assert_eq!(buffer.as_str(), "fn main() {\r\n    \r\n}\r\n");
    assert_eq!(buffer.position(), (1, 4));
    key(&mut app, &screen, KeyCode::Tab, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char('}'), KeyModifiers::NONE);
    let buffer = &app.active_text().expect("open file").document.buffer;
    assert_eq!(buffer.as_str(), "fn main() {\r\n    }\r\n}\r\n");
    key(&mut app, &screen, KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(
        app.active_text()
            .expect("open file")
            .document
            .buffer
            .as_str(),
        "fn main() {\r\n        \r\n}\r\n"
    );
    Ok(())
}

#[test]
fn indents_supported_languages_without_starting_a_server() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let mut app = App::new(folder.path().to_path_buf());
    let mut terminal = Terminal::new(TestBackend::new(80, 20)).expect("test backend initializes");
    for (extension, opener) in [
        ("js", "if (ready) {"),
        ("ts", "if (ready) {"),
        ("c", "if (ready) {"),
        ("cpp", "if (ready) {"),
        ("java", "if (ready) {"),
        ("cs", "if (ready) {"),
        ("py", "if ready:"),
    ] {
        let path = folder.path().join(format!("example.{extension}"));
        fs::write(&path, format!("{opener}\n"))?;
        app.open_startup_path(&path);
        let screen = render(&mut terminal, &mut app);
        key(&mut app, &screen, KeyCode::End, KeyModifiers::NONE);
        key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
        let buffer = &app.active_text().expect("open file").document.buffer;
        assert_eq!(buffer.as_str(), format!("{opener}\n    \n"));
        assert_eq!(buffer.position(), (1, 4));
        assert!(!app.completion_busy());
    }
    Ok(())
}

#[test]
fn renders_nested_and_two_space_indentation_guides() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("main.rs");
    fs::write(
        &path,
        "fn main() {\n    if ready {\n        /**\n         * Docs\n         */\n        run();\n    }\n}\n",
    )?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(80, 16)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let buffer = terminal.backend().buffer();
    let (x, y) = (screen.editor_text.x, screen.editor_text.y);
    for (line, expected) in [0, 1, 2, 2, 2, 2, 1, 0].into_iter().enumerate() {
        let row = y + line as u16;
        let guides = (x..screen.editor_text.right())
            .filter(|&column| buffer[(column, row)].symbol() == "│")
            .count();
        assert_eq!(guides, expected, "line {}", line + 1);
    }
    for column in [x, x + 4] {
        let guide = &buffer[(column, y + 3)];
        assert_eq!(guide.symbol(), "│");
        assert_eq!(guide.fg, Color::Rgb(68, 73, 82));
        assert_eq!(guide.bg, Color::Rgb(18, 18, 18));
    }
    assert_eq!(buffer[(x + 8, y + 3)].symbol(), " ");
    assert_eq!(buffer[(x + 9, y + 3)].symbol(), "*");
    for (column, closing_row) in [(x + 4, y + 6), (x, y + 7)] {
        assert_eq!(buffer[(column, closing_row - 1)].symbol(), "│");
        assert_eq!(buffer[(column, closing_row)].symbol(), "}");
    }

    let path = folder.path().join("nested.js");
    fs::write(&path, "if (ready) {\n  run();\n    nested();\n}\n")?;
    app.open_startup_path(&path);
    let screen = render(&mut terminal, &mut app);
    let buffer = terminal.backend().buffer();
    assert_eq!(
        buffer[(screen.editor_text.x, screen.editor_text.y + 1)].symbol(),
        "│"
    );
    assert_eq!(
        buffer[(screen.editor_text.x, screen.editor_text.y + 2)].symbol(),
        "│"
    );
    assert_eq!(
        buffer[(screen.editor_text.x + 2, screen.editor_text.y + 2)].symbol(),
        "│"
    );
    Ok(())
}

#[test]
fn keeps_indentation_guides_aligned_on_wrapped_lines() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("wrapped.rs");
    fs::write(&path, format!("    let value = \"{}\";\n", "a".repeat(100)))?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(50, 14)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    assert!(
        app.active_text().expect("file is open").views[0]
            .viewport
            .row_count
            > 1
    );
    let buffer = terminal.backend().buffer();
    assert_eq!(
        buffer[(screen.editor_text.x, screen.editor_text.y)].symbol(),
        "│"
    );
    assert_eq!(
        buffer[(screen.editor_text.x, screen.editor_text.y + 1)].symbol(),
        "│"
    );
    Ok(())
}

#[test]
fn auto_closes_and_skips_delimiters_in_supported_languages() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let mut app = App::new(folder.path().to_path_buf());
    let mut terminal = Terminal::new(TestBackend::new(80, 20)).expect("test backend initializes");

    for extension in ["rs", "js", "ts", "py", "c", "cpp", "java", "cs"] {
        let path = folder.path().join(format!("example.{extension}"));
        fs::write(&path, "")?;
        app.open_startup_path(&path);
        let screen = render(&mut terminal, &mut app);

        for (opening, closing) in [
            ('(', ')'),
            ('[', ']'),
            ('{', '}'),
            ('"', '"'),
            ('\'', '\''),
            ('`', '`'),
        ] {
            key(
                &mut app,
                &screen,
                KeyCode::Char(opening),
                KeyModifiers::NONE,
            );
            assert_eq!(
                app.active_text()
                    .expect("open source")
                    .document
                    .buffer
                    .as_str(),
                format!("{opening}{closing}")
            );
            assert_eq!(
                app.active_text()
                    .expect("open source")
                    .document
                    .buffer
                    .position(),
                (0, 1)
            );
            key(&mut app, &screen, KeyCode::Backspace, KeyModifiers::NONE);
            assert_eq!(
                app.active_text()
                    .expect("open source")
                    .document
                    .buffer
                    .as_str(),
                ""
            );

            key(
                &mut app,
                &screen,
                KeyCode::Char(opening),
                KeyModifiers::NONE,
            );
            key(&mut app, &screen, KeyCode::Char('x'), KeyModifiers::NONE);
            key(
                &mut app,
                &screen,
                KeyCode::Char(closing),
                KeyModifiers::NONE,
            );
            assert_eq!(
                app.active_text()
                    .expect("open source")
                    .document
                    .buffer
                    .as_str(),
                format!("{opening}x{closing}")
            );
            assert_eq!(
                app.active_text()
                    .expect("open source")
                    .document
                    .buffer
                    .position(),
                (0, 3)
            );
            key(&mut app, &screen, KeyCode::Char('a'), KeyModifiers::CONTROL);
            key(&mut app, &screen, KeyCode::Backspace, KeyModifiers::NONE);
        }
        assert!(!app.completion_busy());
    }
    Ok(())
}

#[test]
fn saves_incomplete_code_and_keeps_editing_after_the_save() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("main.rs");
    fs::write(&path, "fn main() {}\r\n")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(60, 14)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Home, KeyModifiers::CONTROL);
    key(&mut app, &screen, KeyCode::Char('/'), KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert_eq!(fs::read_to_string(&path)?, "/fn main() {}\r\n");

    app.refresh();
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Char('/'), KeyModifiers::NONE);
    click(&mut app, &screen, menu_target(&screen, Menu::File));
    let screen = render(&mut terminal, &mut app);
    let &(_, save) = screen
        .menu_rows
        .iter()
        .find(|(item, _)| *item == MenuItem::File(Command::Save))
        .expect("the File menu includes Save");
    click(&mut app, &screen, save);
    assert_eq!(fs::read_to_string(&path)?, "//fn main() {}\r\n");
    let document = &app.active_text().expect("file is still open").document;
    assert!(!document.is_dirty());
    assert!(!document.disk_conflict);
    assert_eq!(document.buffer.position(), (0, 2));
    Ok(())
}

#[test]
fn drag_selects_wrapped_code_and_keeps_it_selected_until_an_edit_or_click() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("code.txt");
    fs::write(&path, "short")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(60, 14)).expect("test backend initializes");
    let width = usize::from(render(&mut terminal, &mut app).editor_text.width);
    let source = format!("    {}雪z\r\nnext", "a".repeat(width - 6));
    fs::write(&path, &source)?;
    app.refresh();
    let screen = render(&mut terminal, &mut app);
    let (x, y) = (screen.editor_text.x, screen.editor_text.y);
    let start = Position::new(x + 1, y + 2);
    let end = Position::new(x + 4, y + 1);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        start,
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Drag(MouseButton::Left),
        end,
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Up(MouseButton::Left),
        end,
    );
    mouse(&mut app, &screen, MouseEventKind::Moved, start);
    assert_eq!(active_selection(&app), Some("z\r\nn"));
    let screen = render(&mut terminal, &mut app);
    assert_eq!(
        terminal.backend().buffer()[(end.x, end.y)].bg,
        Color::Rgb(118, 118, 118)
    );

    key(&mut app, &screen, KeyCode::Delete, KeyModifiers::NONE);
    assert_eq!(active_selection(&app), None);
    let tab = app.active_text().expect("file is open");
    assert!(tab.document.buffer.as_str().ends_with("雪ext"));
    key(&mut app, &screen, KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(active_selection(&app), Some("z\r\nn"));
    assert!(!app.active_text().expect("file is open").document.is_dirty());

    let screen = render(&mut terminal, &mut app);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        start,
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Up(MouseButton::Left),
        start,
    );
    assert_eq!(active_selection(&app), None);
    Ok(())
}

#[test]
fn held_selection_scrolls_past_the_last_visible_row() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("lines.txt");
    fs::write(&path, "code\n".repeat(30))?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(60, 10)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let start = screen.editor_text.as_position();
    let edge = Position::new(start.x, screen.editor_text.bottom());
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        start,
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Drag(MouseButton::Left),
        edge,
    );
    let screen = render(&mut terminal, &mut app);
    let top = app.active_text().expect("file is open").views[0].top;
    let length = active_selection(&app).expect("drag selected text").len();
    assert!(app.scroll_text_selection(&screen));
    let screen = render(&mut terminal, &mut app);
    assert_eq!(
        app.active_text().expect("file is open").views[0].top,
        top + 1
    );
    assert_eq!(active_selection(&app).map(str::len), Some(length + 5));
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Up(MouseButton::Left),
        edge,
    );
    assert!(!app.scroll_text_selection(&screen));
    assert_eq!(active_selection(&app).map(str::len), Some(length + 5));
    Ok(())
}

#[test]
fn undo_redo_and_word_deletion_use_the_active_tabs_history() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let first = folder.path().join("first.txt");
    let second = folder.path().join("second.txt");
    fs::write(&first, "end")?;
    fs::write(&second, "second")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&first);
    let mut terminal = Terminal::new(TestBackend::new(60, 14)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    for character in ['a', 'b'] {
        key(
            &mut app,
            &screen,
            KeyCode::Char(character),
            KeyModifiers::NONE,
        );
    }
    app.open_startup_path(&second);
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert!(
        !app.active_text()
            .expect("second is open")
            .document
            .is_dirty()
    );
    key(&mut app, &screen, KeyCode::F(7), KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    let text = |app: &App| {
        app.active_text()
            .expect("first is open")
            .document
            .buffer
            .as_str()
            .to_owned()
    };
    assert_eq!(text(&app), "abend");
    key(&mut app, &screen, KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(text(&app), "end");
    key(&mut app, &screen, KeyCode::Char('y'), KeyModifiers::CONTROL);
    assert_eq!(text(&app), "abend");
    key(&mut app, &screen, KeyCode::Delete, KeyModifiers::CONTROL);
    assert_eq!(text(&app), "ab");
    key(&mut app, &screen, KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(text(&app), "abend");
    key(
        &mut app,
        &screen,
        KeyCode::Char('Z'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(text(&app), "ab");
    key(&mut app, &screen, KeyCode::Char('z'), KeyModifiers::CONTROL);
    key(&mut app, &screen, KeyCode::Char('!'), KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char('y'), KeyModifiers::CONTROL);
    assert_eq!(text(&app), "ab!end");
    Ok(())
}
