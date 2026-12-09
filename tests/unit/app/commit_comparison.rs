//! Exercises history expansion and the split comparison through mouse input.
//!
//! The temporary repository supplies real commit data; the rendered targets
//! drive the same expand and open actions used in the workbench.

use std::{
    fs, io,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseEventKind};
use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Color};

use crate::{
    app::{ComparisonSource, EditorSide, GitAction},
    settings::{BorderColor, EditingOption, Theme},
};

use super::{App, Overlay, Screen, Settings, click, key, mouse, render, screen_contains};

#[test]
fn expands_commit_files_and_compares_the_selected_revisions() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path().join("project");
    fs::create_dir(&root)?;
    let git = |args: &[&str]| -> io::Result<()> {
        let output = Command::new("git").current_dir(&root).args(args).output()?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    };
    git(&["init", "--initial-branch=main"])?;
    git(&["config", "user.name", "Flower Test"])?;
    git(&["config", "user.email", "flower-test@example.invalid"])?;
    git(&["config", "commit.gpgsign", "false"])?;
    let tail = (0..30)
        .map(|i| format!("    // tail {i}\n"))
        .collect::<String>();
    let changed_tail = tail.replace("// tail 20", "// changed tail 20");
    let path = root.join("file [1].rs");
    fs::write(
        &path,
        format!("fn example() {{\n    let value = \"old value\";\n    // same\n{tail}}}\n"),
    )?;
    fs::write(root.join("old name.txt"), "file to rename\n")?;
    fs::write(root.join("deleted.txt"), "deleted content\n")?;
    git(&["add", "--all"])?;
    git(&["commit", "-m", "Initial files"])?;
    fs::write(
        &path,
        format!(
            "fn example() {{\n    let value = \"new value\";\n    let extra = \"extra value\";\n    // same\n{changed_tail}}}\n"
        ),
    )?;
    fs::rename(root.join("old name.txt"), root.join("new name.txt"))?;
    fs::remove_file(root.join("deleted.txt"))?;
    fs::write(root.join("added.txt"), "added content\n")?;
    fs::write(root.join("image.bin"), [0, 1, 2])?;
    git(&["add", "--all"])?;
    git(&["commit", "-m", "Change several files"])?;
    git(&["commit", "--allow-empty", "-m", "No changes"])?;
    fs::write(&path, "worktree contents")?;

    let settings = Settings::at(fixture.path().join("config"), fixture.path().join("state"));
    let mut app = App::start(root.clone(), settings, Some(&root));
    app.open_startup_path(&path);
    app.handle(Event::Paste("unsaved ".into()), &Screen::default());
    app.git.expanded = true;
    app.git_action(GitAction::Toggle);
    settle(&mut app);
    let mut terminal = Terminal::new(TestBackend::new(120, 33)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, target(&screen, GitAction::ShowCommit(0)));
    settle(&mut app);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "No file changes"));
    let commit = target(&screen, GitAction::ShowCommit(1));
    click(&mut app, &screen, commit);
    settle(&mut app);

    let screen = render(&mut terminal, &mut app);
    let latest = screen
        .git_buttons
        .iter()
        .filter_map(|(action, area)| {
            matches!(action, GitAction::CompareCommitFile(1, _)).then_some((*action, *area))
        })
        .collect::<Vec<_>>();
    assert_eq!(latest.len(), 5);
    assert_eq!(latest[0].1.y, commit.y + 1);
    assert_eq!(target(&screen, GitAction::ShowCommit(2)).y, commit.y + 6);
    let file_button = |screen: &Screen, terminal: &Terminal<TestBackend>, name: &str| {
        screen
            .git_buttons
            .iter()
            .find_map(|(action, area)| {
                let text = (area.x..area.right())
                    .map(|x| terminal.backend().buffer()[(x, area.y)].symbol())
                    .collect::<String>();
                (matches!(action, GitAction::CompareCommitFile(1, _)) && text.contains(name))
                    .then_some(*area)
            })
            .expect("changed file is visible")
    };
    click(
        &mut app,
        &screen,
        file_button(&screen, &terminal, "file [1].rs"),
    );
    settle(&mut app);
    let screen = render(&mut terminal, &mut app);
    assert!(matches!(app.overlay, Overlay::None));
    let before = screen.editor_view(EditorSide::Primary).unwrap();
    let after = screen.editor_view(EditorSide::Secondary).unwrap();
    assert!(before.area.right() < after.area.left());
    let row_text = |terminal: &Terminal<TestBackend>, area: Rect, y| {
        (area.x..area.right())
            .map(|x| terminal.backend().buffer()[(x, y)].symbol())
            .collect::<String>()
    };
    let y = before.text.y;
    assert_eq!(y, after.text.y);
    assert!(row_text(&terminal, before.area, y + 1).contains("-  2     let value = \"old value\""));
    assert!(row_text(&terminal, after.area, y + 1).contains("+  2     let value = \"new value\""));
    let cells = terminal.backend().buffer();
    for view in [before, after] {
        assert_eq!(cells[(view.text.x, y)].fg, Color::Rgb(209, 170, 250));
        assert_eq!(
            cells[(view.text.x + 4, y + 1)].fg,
            Color::Rgb(209, 170, 250)
        );
        assert_eq!(
            cells[(view.text.x + 16, y + 1)].fg,
            Color::Rgb(167, 223, 161)
        );
        assert_eq!(
            cells[(view.text.x + 4, y + 3)].fg,
            Color::Rgb(201, 201, 201)
        );
    }
    let removed_color = cells[(before.area.x, y + 1)].fg;
    let added_color = cells[(after.area.x, y + 1)].fg;
    for (view, color) in [(before, removed_color), (after, added_color)] {
        assert!(
            (view.scroll.track.y..view.scroll.track.bottom()).any(|track_y| {
                let cell = &cells[(view.scroll.track.x, track_y)];
                cell.symbol() == "┃" && cell.fg == color
            }),
            "historical changes should be marked on both revision scrollbars"
        );
        assert!(
            (view.scroll.track.y + view.scroll.track.height / 2..view.scroll.track.bottom()).any(
                |track_y| {
                    let cell = &cells[(view.scroll.track.x, track_y)];
                    cell.symbol() == "┃" && cell.fg == color
                }
            ),
            "later historical changes should retain their position on the scrollbar"
        );
    }
    assert_ne!(
        cells[(before.text.x + 4, y + 1)].bg,
        cells[(after.text.x + 4, y + 1)].bg,
    );
    let before_code = Rect::new(
        before.area.x,
        before.text.y,
        before.text.right() - before.area.x,
        before.text.height,
    );
    assert!(row_text(&terminal, before_code, y + 2).trim().is_empty());
    assert!(row_text(&terminal, after.area, y + 2).contains("+  3     let extra"));
    assert!(row_text(&terminal, before.area, y + 3).contains("3     // same"));
    assert!(row_text(&terminal, after.area, y + 3).contains("4     // same"));

    app.settings.preferences.theme = Theme::Terminal;
    app.settings.preferences.border_color = BorderColor::Pink;
    let screen = render(&mut terminal, &mut app);
    let commit_button = screen
        .git_buttons
        .iter()
        .find(|(action, _)| *action == GitAction::Commit)
        .expect("Git commit button is visible")
        .1;
    let commit = &terminal.backend().buffer()[(commit_button.x, commit_button.y)];
    assert_eq!(commit.bg, Color::Rgb(244, 155, 204));
    assert_eq!(commit.fg, Color::Black);

    app.settings.preferences.theme = Theme::Light;
    render(&mut terminal, &mut app);
    let cells = terminal.backend().buffer();
    assert_eq!(
        cells[(before.text.x + 4, y + 1)].bg,
        Color::Rgb(246, 225, 228)
    );
    assert_eq!(
        cells[(after.text.x + 4, y + 1)].bg,
        Color::Rgb(219, 238, 226)
    );
    assert_eq!(
        cells[(before.text.x + 4, y + 1)].fg,
        Color::Rgb(101, 53, 134)
    );

    app.settings
        .preferences
        .editing
        .toggle(EditingOption::LineNumbers);
    let screen = render(&mut terminal, &mut app);
    let before = screen.editor_view(EditorSide::Primary).unwrap();
    let after = screen.editor_view(EditorSide::Secondary).unwrap();
    assert_eq!(before.text.x, before.area.x + 1);
    assert_eq!(after.text.x, after.area.x + 1);
    assert!(row_text(&terminal, before.area, y + 1).starts_with("-    let value"));
    assert!(row_text(&terminal, after.area, y + 1).starts_with("+    let value"));
    mouse(
        &mut app,
        &screen,
        MouseEventKind::ScrollDown,
        before.text.as_position(),
    );
    let scrolled = render(&mut terminal, &mut app);
    assert!(row_text(&terminal, before.area, y).starts_with("     // same"));
    assert!(row_text(&terminal, after.area, y).starts_with("     // same"));

    app.handle(Event::Paste("should not edit".into()), &scrolled);
    key(&mut app, &scrolled, KeyCode::Char('x'), KeyModifiers::NONE);
    key(
        &mut app,
        &scrolled,
        KeyCode::Char('s'),
        KeyModifiers::CONTROL,
    );
    assert_eq!(fs::read_to_string(&path)?, "worktree contents");
    click(&mut app, &scrolled, scrolled.comparison_close);
    assert_eq!(
        app.active_text().unwrap().document.buffer.as_str(),
        "unsaved worktree contents"
    );

    for (name, expected) in [
        ("added.txt", "added content"),
        ("deleted.txt", "deleted content"),
        ("new name.txt", "old name.txt → new name.txt"),
        ("image.bin", "Binary file"),
    ] {
        let screen = render(&mut terminal, &mut app);
        click(&mut app, &screen, file_button(&screen, &terminal, name));
        settle(&mut app);
        render(&mut terminal, &mut app);
        assert!(screen_contains(&terminal, expected), "{expected}");
    }

    app.refresh_source_control(true);
    settle(&mut app);
    let screen = render(&mut terminal, &mut app);
    assert!(
        screen
            .git_buttons
            .iter()
            .any(|(action, _)| matches!(action, GitAction::CompareCommitFile(1, _)))
    );
    click(&mut app, &screen, target(&screen, GitAction::ShowCommit(1)));
    let screen = render(&mut terminal, &mut app);
    assert!(
        !screen
            .git_buttons
            .iter()
            .any(|(action, _)| matches!(action, GitAction::CompareCommitFile(1, _)))
    );
    click(&mut app, &screen, target(&screen, GitAction::ShowCommit(2)));
    settle(&mut app);
    let screen = render(&mut terminal, &mut app);
    click(
        &mut app,
        &screen,
        target(&screen, GitAction::CompareCommitFile(2, 0)),
    );
    settle(&mut app);
    let comparison = app.git.comparison.as_ref().unwrap();
    assert!(comparison.rows.iter().all(|row| row[0].is_none()));
    assert!(
        comparison
            .rows
            .iter()
            .any(|row| row[1].as_ref().is_some_and(|line| line.changed))
    );
    Ok(())
}

#[test]
fn opens_worktree_changes_as_split_comparisons_against_head() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path().join("project");
    fs::create_dir(&root)?;
    let git = |args: &[&str]| -> io::Result<()> {
        let output = Command::new("git").current_dir(&root).args(args).output()?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    };
    git(&["init", "--initial-branch=main"])?;
    git(&["config", "user.name", "Flower Test"])?;
    git(&["config", "user.email", "flower-test@example.invalid"])?;
    git(&["config", "commit.gpgsign", "false"])?;
    fs::write(root.join("tracked.rs"), "old line\nkeep line\n")?;
    fs::write(root.join("deleted.rs"), "removed line\n")?;
    git(&["add", "--all"])?;
    git(&["commit", "-m", "Initial file"])?;

    fs::write(root.join("tracked.rs"), "staged line\nkeep line\n")?;
    git(&["add", "tracked.rs"])?;
    fs::write(root.join("tracked.rs"), "working line\nkeep line\n")?;
    fs::write(root.join("untracked.rs"), "new file\nkeep line\n")?;
    fs::remove_file(root.join("deleted.rs"))?;
    fs::write(root.join("image.bin"), [0, 1, 2])?;

    let settings = Settings::at(fixture.path().join("config"), fixture.path().join("state"));
    let mut app = App::start(root.clone(), settings, Some(&root));
    app.git_action(GitAction::Toggle);
    settle(&mut app);
    let mut terminal = Terminal::new(TestBackend::new(120, 33)).expect("test backend initializes");

    let screen = render(&mut terminal, &mut app);
    click(
        &mut app,
        &screen,
        diff_file_target(&screen, &terminal, "tracked.rs"),
    );
    settle(&mut app);
    let screen = render(&mut terminal, &mut app);
    let comparison = app
        .git
        .comparison
        .as_ref()
        .expect("working-tree comparison opens");
    assert!(matches!(&comparison.source, ComparisonSource::WorkingTree));
    let before = screen.editor_view(EditorSide::Primary).unwrap();
    let after = screen.editor_view(EditorSide::Secondary).unwrap();
    assert!(before.area.right() < after.area.left());
    assert!(comparison_row_text(&terminal, before.area, before.text.y).contains("old line"));
    assert!(comparison_row_text(&terminal, after.area, after.text.y).contains("working line"));
    assert!(
        !comparison
            .rows
            .iter()
            .flat_map(|row| row.iter().flatten())
            .any(|line| line.text == "staged line"),
        "the comparison shows HEAD against the final working-tree contents"
    );
    assert!(screen_contains(&terminal, "Before · HEAD"));
    assert!(screen_contains(&terminal, "After · working tree"));

    click(&mut app, &screen, screen.comparison_close);
    let screen = render(&mut terminal, &mut app);
    click(
        &mut app,
        &screen,
        diff_file_target(&screen, &terminal, "untracked.rs"),
    );
    settle(&mut app);
    let screen = render(&mut terminal, &mut app);
    let comparison = app
        .git
        .comparison
        .as_ref()
        .expect("untracked comparison opens");
    assert!(matches!(&comparison.source, ComparisonSource::WorkingTree));
    assert!(comparison.rows.iter().all(|row| row[0].is_none()));
    let after = screen.editor_view(EditorSide::Secondary).unwrap();
    assert!(comparison_row_text(&terminal, after.area, after.text.y).contains("new file"));

    click(&mut app, &screen, screen.comparison_close);
    let screen = render(&mut terminal, &mut app);
    click(
        &mut app,
        &screen,
        diff_file_target(&screen, &terminal, "deleted.rs"),
    );
    settle(&mut app);
    let screen = render(&mut terminal, &mut app);
    let comparison = app
        .git
        .comparison
        .as_ref()
        .expect("deleted comparison opens");
    assert!(comparison.rows.iter().all(|row| row[1].is_none()));
    let before = screen.editor_view(EditorSide::Primary).unwrap();
    assert!(comparison_row_text(&terminal, before.area, before.text.y).contains("removed line"));

    click(&mut app, &screen, screen.comparison_close);
    let screen = render(&mut terminal, &mut app);
    click(
        &mut app,
        &screen,
        diff_file_target(&screen, &terminal, "image.bin"),
    );
    settle(&mut app);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Binary file"));
    Ok(())
}

fn comparison_row_text(terminal: &Terminal<TestBackend>, area: Rect, y: u16) -> String {
    (area.x..area.right())
        .map(|x| terminal.backend().buffer()[(x, y)].symbol())
        .collect()
}

fn diff_file_target(screen: &Screen, terminal: &Terminal<TestBackend>, name: &str) -> Rect {
    screen
        .git_buttons
        .iter()
        .find_map(|(action, area)| {
            let text = (area.x..area.right())
                .map(|x| terminal.backend().buffer()[(x, area.y)].symbol())
                .collect::<String>();
            (matches!(action, GitAction::Diff(_)) && text.contains(name)).then_some(*area)
        })
        .expect("working-tree file is visible")
}

fn target(screen: &Screen, action: GitAction) -> Rect {
    screen
        .git_buttons
        .iter()
        .find(|(candidate, _)| *candidate == action)
        .expect("Git action is visible")
        .1
}

fn settle(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.git.needs_poll() {
        assert!(Instant::now() < deadline, "the Git worker timed out");
        if !app.poll_source_control() {
            thread::sleep(Duration::from_millis(10));
        }
    }
}
