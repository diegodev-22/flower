//! Checks Git line marks through editor startup, edits, and workbench rendering.

use std::{
    fs, io,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, style::Color};

use super::{App, key, render};
use crate::settings::BorderColor;

#[test]
fn marks_only_changed_lines_with_the_selected_theme_and_clears_after_commit() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let path = root.join("code.txt");
    initialize(root)?;
    fs::write(
        &path,
        "keep one\r\nreplace this\r\nkeep three\r\nkeep four\r\n",
    )?;
    git(root, &["add", "code.txt"])?;
    git(root, &["commit", "-m", "Initial file"])?;
    fs::write(&path, "keep one\nmodified\nkeep three\nkeep four\n")?;
    git(root, &["add", "code.txt"])?;

    let mut app = App::new(root.to_path_buf());
    app.settings.preferences.border_color = BorderColor::Purple;
    app.open_startup_path(&path);
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    for code in [KeyCode::Down, KeyCode::Down, KeyCode::End] {
        key(&mut app, &screen, code, KeyModifiers::NONE);
    }
    app.handle(Event::Paste("\nnew unsaved line".into()), &screen);
    let now = Instant::now();
    wait_for_marks(&mut app, now);
    let screen = render(&mut terminal, &mut app);
    let x = screen.editor_text.right();
    let y = screen.editor_text.y;
    let buffer = terminal.backend().buffer();
    let purple = Color::Rgb(190, 149, 249);
    let gutter = screen.editor_text.x - 1;
    for column in [gutter, x] {
        assert_eq!(buffer[(column, y + 1)].symbol(), "╏");
        assert_eq!(buffer[(column, y + 1)].fg, purple);
        assert_eq!(buffer[(column, y + 3)].symbol(), "┃");
        assert_eq!(buffer[(column, y + 3)].fg, purple);
        for row in [0, 2, 4, 5] {
            assert_eq!(buffer[(column, y + row)].symbol(), " ");
        }
    }
    assert!(
        screen.editor_scroll.track.is_empty(),
        "short files still fit"
    );

    key(&mut app, &screen, KeyCode::Char('s'), KeyModifiers::CONTROL);
    git(root, &["add", "code.txt"])?;
    git(root, &["commit", "-m", "Save edits"])?;
    wait_for_marks(&mut app, now + Duration::from_secs(3));
    render(&mut terminal, &mut app);
    for row in 0..6 {
        assert_eq!(terminal.backend().buffer()[(x, y + row)].symbol(), " ");
        assert_eq!(terminal.backend().buffer()[(gutter, y + row)].symbol(), " ");
    }
    Ok(())
}

#[test]
fn new_files_in_an_unborn_repository_have_added_marks_but_ignored_files_do_not() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    initialize(root)?;
    let nested = root.join("nested");
    fs::create_dir(&nested)?;
    fs::write(root.join(".gitignore"), "*.ignored\n")?;
    let new = nested.join("[example] ñ.txt");
    let ignored = nested.join("note.ignored");
    let text = "one line\n".repeat(140);
    fs::write(&new, &text)?;
    fs::write(&ignored, &text)?;
    let mut app = App::new(root.to_path_buf());
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    app.open_startup_path(&new);
    wait_for_marks(&mut app, Instant::now());
    let screen = render(&mut terminal, &mut app);
    let x = screen.editor_text.right();
    let y = screen.editor_text.y;
    let bottom = screen.editor_text.bottom() - 1;
    assert_eq!(terminal.backend().buffer()[(x, y)].symbol(), "┃");
    assert_eq!(terminal.backend().buffer()[(x, bottom)].symbol(), "┃");

    app.open_startup_path(&ignored);
    wait_for_marks(&mut app, Instant::now());
    let screen = render(&mut terminal, &mut app);
    assert_eq!(
        terminal.backend().buffer()[(screen.editor_text.right(), screen.editor_text.y)].symbol(),
        " "
    );
    Ok(())
}

fn wait_for_marks(app: &mut App, now: Instant) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.update_line_markers(now, true);
        if !app.line_markers_busy() {
            break;
        }
        assert!(Instant::now() < deadline, "line marker worker timed out");
        thread::sleep(Duration::from_millis(5));
    }
}

fn initialize(root: &Path) -> io::Result<()> {
    git(root, &["init", "--initial-branch=main"])?;
    git(root, &["config", "user.name", "Noria Test"])?;
    git(
        root,
        &["config", "user.email", "noria-test@example.invalid"],
    )?;
    git(root, &["config", "commit.gpgsign", "false"])?;
    git(root, &["config", "core.autocrlf", "false"])
}

fn git(root: &Path, args: &[&str]) -> io::Result<()> {
    let output = Command::new("git").current_dir(root).args(args).output()?;
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
