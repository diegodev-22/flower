//! Exercises reopening projects with isolated, on-disk user state.
//!
//! Startup, project switching, and explorer assertions share temporary paths
//! so the tests do not alter a real user workspace.

use std::{
    fs, io,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseEventKind};
use ratatui::{Terminal, backend::TestBackend, style::Color};

use super::{App, Screen, Settings, click, key, mouse, render, screen_contains};

#[test]
fn creates_entries_from_the_hovered_explorer_toolbar_without_overwriting() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let project = cwd.join("project");
    fs::create_dir(&project)?;
    fs::create_dir(project.join("existing"))?;
    let settings = Settings::at(cwd.join("config"), cwd.join("state"));
    let mut app = App::start(cwd.to_path_buf(), settings, Some(&project));
    let mut terminal = Terminal::new(TestBackend::new(110, 25)).expect("test backend initializes");

    let screen = render(&mut terminal, &mut app);
    assert!(screen.explorer_search.is_empty());
    assert!(screen.explorer_new_file.is_empty());
    assert!(screen.explorer_new_folder.is_empty());
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        screen.explorer_rows.as_position(),
    );
    let screen = render(&mut terminal, &mut app);
    assert!(!screen.explorer_new_file.is_empty());
    assert_eq!(
        screen.explorer_new_file.right(),
        screen.explorer_new_folder.x
    );
    assert_eq!(
        screen.explorer_new_folder.right() + 1,
        screen.explorer.right()
    );

    click(&mut app, &screen, screen.explorer_new_folder);
    let dialog = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "New Folder"));
    app.handle(Event::Paste("../outside".into()), &dialog);
    key(&mut app, &dialog, KeyCode::Enter, KeyModifiers::NONE);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "without a path"));
    assert!(!cwd.join("outside").exists());
    key(&mut app, &dialog, KeyCode::Char('a'), KeyModifiers::CONTROL);
    app.handle(Event::Paste("notes ñ".into()), &dialog);
    click(&mut app, &dialog, dialog.accept);
    let notes = project.join("notes ñ");
    assert!(notes.is_dir());
    assert!(!project.join("existing").join("notes ñ").exists());
    assert_eq!(
        app.explorer
            .as_ref()
            .and_then(|tree| tree.selected_entry())
            .map(|entry| entry.path.clone()),
        Some(notes.canonicalize()?),
    );

    let screen = render(&mut terminal, &mut app);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        screen.explorer_rows.as_position(),
    );
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.explorer_new_file);
    let dialog = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "New File"));
    let existing = notes.join("existing.txt");
    fs::write(&existing, "preserve this")?;
    app.handle(Event::Paste("existing.txt".into()), &dialog);
    key(&mut app, &dialog, KeyCode::Enter, KeyModifiers::NONE);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "already exists"));
    assert_eq!(fs::read_to_string(&existing)?, "preserve this");
    key(&mut app, &dialog, KeyCode::Char('a'), KeyModifiers::CONTROL);
    app.handle(Event::Paste("new file.md".into()), &dialog);
    key(&mut app, &dialog, KeyCode::Enter, KeyModifiers::NONE);
    let path = notes.join("new file.md");
    assert_eq!(fs::read_to_string(&path)?, "");
    let path = path.canonicalize()?;
    assert_eq!(app.current_path(), Some(path.as_path()));
    let screen = render(&mut terminal, &mut app);
    assert!(
        app.explorer
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .any(|entry| entry.path == path)
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        screen.editor.as_position(),
    );
    let hidden = render(&mut terminal, &mut app);
    assert!(hidden.explorer_search.is_empty());
    assert!(hidden.explorer_new_file.is_empty());
    assert!(hidden.explorer_new_folder.is_empty());
    Ok(())
}

#[test]
fn remembers_the_last_folder_and_prefers_an_explicit_startup_path() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let project = cwd.join("Proyecto ñ");
    let other = cwd.join("other");
    fs::create_dir(&project)?;
    fs::create_dir(&other)?;
    fs::write(cwd.join("file.txt"), "standalone file")?;
    let start = |path| {
        App::start(
            cwd.to_path_buf(),
            Settings::at(cwd.join("config"), cwd.join("state")),
            path,
        )
    };

    let mut app = start(None);
    assert!(app.explorer.is_none());
    let screen = Screen::default();
    key(
        &mut app,
        &screen,
        KeyCode::Char('O'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    app.handle(Event::Paste(String::from("Proyecto ñ")), &screen);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    drop(app);

    let app = start(None);
    assert_eq!(root(&app), Some(project.canonicalize()?.as_path()));
    drop(app);

    let mut app = start(Some(Path::new("file.txt")));
    assert!(app.explorer.is_none());
    assert_eq!(
        app.active_text()
            .expect("explicit file opened")
            .document
            .buffer
            .as_str(),
        "standalone file",
    );
    app.checkpoint_workspace();
    drop(app);
    let app = start(None);
    assert_eq!(root(&app), Some(project.canonicalize()?.as_path()));
    drop(app);

    let app = start(Some(Path::new("other")));
    assert_eq!(root(&app), Some(other.canonicalize()?.as_path()));
    drop(app);
    let app = start(None);
    assert_eq!(root(&app), Some(other.canonicalize()?.as_path()));
    drop(app);
    Ok(())
}

#[test]
fn starts_without_a_project_when_the_saved_folder_is_missing() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let project = cwd.join("removed");
    fs::create_dir(&project)?;
    let settings = || Settings::at(cwd.join("config"), cwd.join("state"));
    let mut app = App::start(cwd.to_path_buf(), settings(), Some(&project));
    assert!(app.explorer.is_some());
    wait_for_status(&mut app);
    drop(app);
    fs::remove_dir(&project)?;

    let app = App::start(cwd.to_path_buf(), settings(), None);
    assert!(app.explorer.is_none());
    assert!(
        app.status()
            .expect("project restore error")
            .render(app.language())
            .starts_with("Could not reopen the last project")
    );
    Ok(())
}

#[test]
fn switching_projects_clears_all_clean_tabs_and_editor_groups() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let first = cwd.join("first");
    let second = cwd.join("second");
    fs::create_dir(&first)?;
    fs::create_dir(&second)?;
    fs::write(first.join("one.md"), "# one")?;
    fs::write(first.join("two.txt"), "two")?;
    fs::write(second.join("three.txt"), "three")?;
    let mut app = App::start(
        cwd.to_path_buf(),
        Settings::at(cwd.join("config"), cwd.join("state")),
        Some(&first),
    );
    app.open_startup_path(Path::new("two.txt"));
    app.open_startup_path(Path::new("one.md"));
    app.preview_markdown(true);
    assert_eq!(app.tabs.len(), 2);
    assert!(app.split_active.is_some());
    assert!(app.previews.iter().any(Option::is_some));

    let screen = Screen::default();
    key(
        &mut app,
        &screen,
        KeyCode::Char('O'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    app.handle(Event::Paste(second.display().to_string()), &screen);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);

    assert_eq!(root(&app), Some(second.canonicalize()?.as_path()));
    assert!(app.tabs.is_empty());
    assert!(app.active.is_none());
    assert!(app.split_active.is_none());
    assert!(app.previews.iter().all(Option::is_none));
    assert!(matches!(app.overlay, super::super::Overlay::None));
    Ok(())
}

#[test]
fn dirty_tabs_require_confirmation_before_switching_projects() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let first = cwd.join("first");
    let second = cwd.join("second");
    fs::create_dir(&first)?;
    fs::create_dir(&second)?;
    fs::write(first.join("one.txt"), "one")?;
    fs::write(first.join("two.txt"), "two")?;
    let mut app = App::start(
        cwd.to_path_buf(),
        Settings::at(cwd.join("config"), cwd.join("state")),
        Some(&first),
    );
    app.open_startup_path(Path::new("one.txt"));
    app.open_startup_path(Path::new("two.txt"));
    app.handle(Event::Paste(String::from("unsaved")), &Screen::default());

    let screen = Screen::default();
    let open_project = |app: &mut App| {
        key(
            app,
            &screen,
            KeyCode::Char('O'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        );
        app.handle(Event::Paste(second.display().to_string()), &screen);
        key(app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    };

    open_project(&mut app);
    assert!(matches!(
        app.overlay,
        super::super::Overlay::ConfirmDiscard(super::super::DiscardAction::SwitchProject)
    ));
    assert_eq!(root(&app), Some(first.canonicalize()?.as_path()));
    assert_eq!(app.tabs.len(), 2);

    key(&mut app, &screen, KeyCode::Char('n'), KeyModifiers::NONE);
    assert_eq!(root(&app), Some(first.canonicalize()?.as_path()));
    assert_eq!(app.tabs.len(), 2);
    assert!(app.tabs.iter().any(|tab| tab.is_dirty()));

    open_project(&mut app);
    key(&mut app, &screen, KeyCode::Char('y'), KeyModifiers::NONE);
    assert_eq!(root(&app), Some(second.canonicalize()?.as_path()));
    assert!(app.tabs.is_empty());
    assert!(app.active.is_none());
    assert!(app.split_active.is_none());
    Ok(())
}

#[test]
fn reports_project_languages_and_uses_the_active_files_own_syntax() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let cwd = fixture.path();
    let project = cwd.join("project");
    fs::create_dir(&project)?;
    for (name, text) in [
        ("Cargo.toml", "[package]\nname = \"example\"\n"),
        ("package.json", "{}"),
        ("tsconfig.json", "{}"),
        ("readme.txt", "project notes"),
        ("script", "#!/usr/bin/env python3\nprint(\"hello\")\n"),
    ] {
        fs::write(project.join(name), text)?;
    }
    let settings = Settings::at(cwd.join("config"), cwd.join("state"));
    let mut app = App::start(cwd.to_path_buf(), settings, Some(&project));
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Rust, TypeScript"));

    app.open_startup_path(Path::new("script"));
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Python  |  Ln 1, Col 1"));
    fs::write(
        project.join("script"),
        "#!/usr/bin/env node\nconst message = \"hello\";\n",
    )?;
    app.refresh();
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "JavaScript  |  Ln 1, Col 1"));

    app.open_startup_path(Path::new("readme.txt"));
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Plain Text  |  Ln 1, Col 1"));
    Ok(())
}

#[test]
fn decorates_explorer_files_and_collapsed_folders_with_git_changes() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let repo = folder.path().join("repo");
    let project = repo.join("workspace");
    fs::create_dir_all(project.join("config/deep"))?;
    fs::create_dir(project.join("new folder"))?;
    let git = |args: &[&str]| -> io::Result<()> {
        let output = Command::new("git").current_dir(&repo).args(args).output()?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    };
    git(&["init"])?;
    git(&["config", "user.name", "Flower Test"])?;
    git(&["config", "user.email", "flower-test@example.invalid"])?;
    git(&["config", "commit.gpgsign", "false"])?;
    fs::write(project.join("config/env.ts"), "old\n")?;
    fs::write(project.join("config/deep/nested.ts"), "nested\n")?;
    fs::write(project.join("clean.ts"), "clean\n")?;
    fs::write(repo.join(".gitignore"), "*.ignored\n")?;
    git(&["add", "--all"])?;
    git(&["commit", "-m", "Initial files"])?;
    fs::write(project.join("config/env.ts"), "changed\n")?;
    fs::write(project.join("new folder/client.ts"), "new\n")?;
    fs::write(project.join("client ñ.ts"), "untracked\n")?;
    fs::write(project.join("staged.ts"), "staged\n")?;
    fs::write(project.join("temp.ignored"), "ignored\n")?;
    git(&["add", "--", "workspace/staged.ts"])?;

    let settings = Settings::at(folder.path().join("config"), folder.path().join("state"));
    let mut app = App::start(folder.path().to_path_buf(), settings, Some(&project));
    app.settings.preferences.border_color = crate::settings::BorderColor::Purple;
    wait_for_status(&mut app);
    assert!(app.git.repo.is_none(), "hidden panel does not load history");
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    assert!(screen.git_panel.is_empty());
    let title_icon = &terminal.backend().buffer()[(screen.explorer.x + 2, screen.explorer.y + 1)];
    assert_eq!(title_icon.symbol(), "▾");
    assert_eq!(title_icon.fg, Color::Rgb(190, 149, 249));
    let decoration = |app: &App, screen: &Screen, terminal: &Terminal<TestBackend>, name: &str| {
        let explorer = app.explorer.as_ref().expect("workspace is open");
        let index = explorer
            .rows
            .iter()
            .position(|entry| entry.path.file_name().is_some_and(|file| file == name))
            .expect("entry is listed");
        let area = screen.explorer_rows;
        let y = area.y + (index - explorer.top) as u16;
        let buffer = terminal.backend().buffer();
        let entry = &explorer.rows[index];
        let name_column = 3 + entry.depth() * 2 + 2 * usize::from(entry.directory);
        let color = buffer[(area.x + name_column as u16, y)].fg;
        let badge = buffer[(area.right() + 1, y)].symbol().to_owned();
        (color, badge)
    };
    let amber = Color::Rgb(245, 192, 101);
    let green = Color::Rgb(115, 201, 145);
    for (name, color, badge) in [
        ("config", Color::White, "•"),
        ("new folder", green, "•"),
        ("client ñ.ts", green, "U"),
        ("staged.ts", green, "A"),
        ("clean.ts", Color::Rgb(232, 232, 232), " "),
        ("temp.ignored", Color::Rgb(232, 232, 232), " "),
    ] {
        assert_eq!(
            decoration(&app, &screen, &terminal, name),
            (color, badge.to_owned()),
            "{name}"
        );
    }
    key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert_eq!(
        decoration(&app, &screen, &terminal, "env.ts"),
        (amber, "M".to_owned())
    );
    let explorer = app.explorer.as_ref().expect("workspace is open");
    let entry_row = |name: &str| {
        explorer
            .rows
            .iter()
            .position(|entry| entry.path.file_name().is_some_and(|file| file == name))
            .expect("entry is listed")
    };
    let tree_symbol = |index: usize, column: u16| {
        let y = screen.explorer_rows.y + (index - explorer.top) as u16;
        terminal.backend().buffer()[(screen.explorer_rows.x + column, y)]
            .symbol()
            .to_owned()
    };
    let config_row = entry_row("config");
    assert_eq!(tree_symbol(config_row, 0), " ");
    assert_eq!(tree_symbol(config_row, 1), "├");
    assert_eq!(tree_symbol(config_row, 2), "─");
    assert_eq!(tree_symbol(config_row, 3), "▾");
    assert_eq!(tree_symbol(config_row, 5), "c");
    let icon_y = screen.explorer_rows.y + (config_row - explorer.top) as u16;
    assert_eq!(
        terminal.backend().buffer()[(screen.explorer_rows.x + 3, icon_y)].fg,
        Color::Rgb(190, 149, 249)
    );
    let nested_row = entry_row("env.ts");
    assert_eq!(tree_symbol(nested_row, 1), "│");
    assert_eq!(tree_symbol(nested_row, 2), " ");
    assert_eq!(tree_symbol(nested_row, 3), "└");
    assert_eq!(tree_symbol(nested_row, 5), "e");
    let deep_row = entry_row("deep");
    assert_eq!(tree_symbol(deep_row, 1), "│");
    assert_eq!(tree_symbol(deep_row, 3), "├");
    assert_eq!(tree_symbol(deep_row, 5), "▸");
    assert_eq!(tree_symbol(deep_row, 7), "d");

    key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    let explorer = app.explorer.as_ref().expect("workspace is open");
    let nested_row = explorer
        .rows
        .iter()
        .position(|entry| {
            entry
                .path
                .file_name()
                .is_some_and(|file| file == "nested.ts")
        })
        .expect("nested file is listed");
    let y = screen.explorer_rows.y + (nested_row - explorer.top) as u16;
    let tree_symbol = |column: u16| {
        terminal.backend().buffer()[(screen.explorer_rows.x + column, y)]
            .symbol()
            .to_owned()
    };
    assert_eq!(tree_symbol(1), "│");
    assert_eq!(tree_symbol(2), " ");
    assert_eq!(tree_symbol(3), "│");
    assert_eq!(tree_symbol(5), "└");
    assert_eq!(tree_symbol(7), "n");

    git(&["add", "--all"])?;
    git(&["commit", "-m", "Save changes"])?;
    key(&mut app, &screen, KeyCode::F(5), KeyModifiers::NONE);
    wait_for_status(&mut app);
    let screen = render(&mut terminal, &mut app);
    assert_eq!(
        decoration(&app, &screen, &terminal, "env.ts"),
        (Color::Rgb(232, 232, 232), " ".to_owned())
    );
    assert_eq!(decoration(&app, &screen, &terminal, "config").1, " ");
    Ok(())
}

fn wait_for_status(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.git.needs_poll() {
        assert!(Instant::now() < deadline, "Git status did not finish");
        if !app.poll_source_control() {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn root(app: &App) -> Option<&Path> {
    app.explorer
        .as_ref()
        .map(|explorer| explorer.root.as_path())
}
