//! Checks Git line marks through editor startup, edits, and workbench rendering.
//!
//! Local repositories provide the committed baseline. Assertions cover both
//! the current text's gutter and the compressed scrollbar representation.

use std::{
    fs, io,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseEventKind};
use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::Position,
    style::{Color, Modifier},
};

use super::{App, key, mouse, render};
use crate::settings::{BorderColor, EditingOption};

const GREEN: Color = Color::Rgb(115, 201, 145);
const YELLOW: Color = Color::Rgb(246, 214, 113);

#[test]
fn marks_only_changed_lines_by_kind_and_clears_after_commit() -> io::Result<()> {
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
    let gutter = screen.editor_text.x - 1;
    for column in [gutter, x] {
        assert_eq!(buffer[(column, y + 1)].symbol(), "┃");
        assert_eq!(buffer[(column, y + 1)].fg, YELLOW);
        assert_eq!(buffer[(column, y + 3)].symbol(), "┃");
        assert_eq!(buffer[(column, y + 3)].fg, GREEN);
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
fn keeps_a_solid_yellow_track_mark_when_changes_share_the_scroll_thumb_cell() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let path = root.join("code.txt");
    let tail = "unchanged\n".repeat(140);
    initialize(root)?;
    fs::write(&path, format!("original\n{tail}"))?;
    git(root, &["add", "code.txt"])?;
    git(root, &["commit", "-m", "Initial file"])?;
    fs::write(&path, format!("modified\ninserted\n{tail}"))?;

    let mut app = App::new(root.to_path_buf());
    app.open_startup_path(&path);
    wait_for_marks(&mut app, Instant::now());
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let text = screen.editor_text;
    let point = Position::new(text.right(), text.y);
    mouse(&mut app, &screen, MouseEventKind::Moved, point);
    let screen = render(&mut terminal, &mut app);
    assert!(screen.editor_scroll.thumb.contains(point));
    let buffer = terminal.backend().buffer();
    let track = &buffer[point];
    assert_eq!(track.symbol(), "┃");
    assert_eq!(track.fg, YELLOW);
    assert!(!track.modifier.contains(Modifier::REVERSED));
    assert_eq!(buffer[(text.x - 1, text.y)].fg, YELLOW);
    assert_eq!(buffer[(text.x - 1, text.y + 1)].fg, GREEN);

    app.settings
        .preferences
        .editing
        .toggle(EditingOption::LineNumbers);
    let screen = render(&mut terminal, &mut app);
    let text = screen.editor_text;
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(text.x - 1, text.y)].symbol(), "┃");
    assert_eq!(buffer[(text.x - 1, text.y)].fg, YELLOW);
    assert_eq!(buffer[(text.x - 1, text.y + 1)].fg, GREEN);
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
    git(root, &["config", "user.name", "Flower Test"])?;
    git(
        root,
        &["config", "user.email", "flower-test@example.invalid"],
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
