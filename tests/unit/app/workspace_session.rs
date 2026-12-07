//! Exercises durable workbench state and isolation between editor instances.
//!
//! Tests reopen temporary snapshots through the startup path to verify
//! migration, missing-file recovery, and instance ownership.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crossterm::event::{Event, KeyCode, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};

use super::{
    super::{EditorSide, Focus, GitAction},
    App, Screen, Settings, key, render, screen_contains,
};

#[test]
fn restores_tabs_expanded_folders_split_preview_and_git_panel() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let project = cwd.join("project");
    let notes = project.join("docs/niño/notes.md");
    let source = project.join("source.txt");
    fs::create_dir_all(notes.parent().expect("notes are nested"))?;
    fs::write(
        &notes,
        format!("# Notes\n\n{}# Last section\n", "Paragraph.\n\n".repeat(40)),
    )?;
    fs::write(&source, "on disk")?;
    let mut app = start(cwd, Some(&project));
    let screen = Screen::default();
    for code in [KeyCode::Right, KeyCode::Down, KeyCode::Right] {
        key(&mut app, &screen, code, KeyModifiers::NONE);
    }
    app.open_startup_path(&source);
    app.handle(Event::Paste("unsaved ".into()), &screen);
    app.open_startup_path(&notes);
    key(&mut app, &screen, KeyCode::F(9), KeyModifiers::SHIFT);
    app.editor_split_width = Some(31);
    app.focus_editor_side(EditorSide::Secondary);
    let mut terminal = Terminal::new(TestBackend::new(120, 28)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::End, KeyModifiers::NONE);
    render(&mut terminal, &mut app);
    let preview_top = app.markdown_preview(EditorSide::Secondary).unwrap().0.top;
    let source_top = app.tabs[1].text().unwrap().views[0].top;
    assert!(preview_top > 0 && source_top > 0);
    app.git_action(GitAction::Toggle);
    app.git.height = Some(9);
    app.checkpoint_workspace();
    drop(app);

    let mut app = start(cwd, Some(&project));
    let notes = notes.canonicalize()?;
    assert_eq!(tab_paths(&app), [source.canonicalize()?, notes.clone()]);
    assert_eq!(
        app.tabs[0].text().unwrap().document.buffer.as_str(),
        "on disk"
    );
    assert_eq!(app.active, Some(1));
    assert_eq!(app.split_active, Some(1));
    assert_eq!(app.editor_side, EditorSide::Secondary);
    assert_eq!(app.editor_split_width, Some(31));
    assert!(app.editor_is_preview(EditorSide::Secondary));
    assert!(app.focus == Focus::Git);
    assert_eq!(app.git.height, Some(9));
    let tree = app.explorer.as_ref().expect("project restored");
    assert!(tree.rows.iter().any(|row| row.path == notes));
    assert_eq!(
        tree.selected_entry().expect("selection restored").path,
        project.join("docs/niño").canonicalize()?
    );
    let screen = render(&mut terminal, &mut app);
    assert!(!screen.git_panel.is_empty());
    assert_eq!(screen.editor_views.len(), 2);
    assert!(screen_contains(&terminal, "Markdown Preview"));
    assert_eq!(
        app.markdown_preview(EditorSide::Secondary).unwrap().0.top,
        preview_top
    );
    assert_eq!(app.tabs[1].text().unwrap().views[0].top, source_top);
    Ok(())
}

#[test]
fn concurrent_instances_start_empty_and_do_not_replace_the_saved_session() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let project = cwd.join("first");
    let other = cwd.join("second");
    fs::create_dir(&project)?;
    fs::create_dir(&other)?;
    let file = project.join("one.txt");
    fs::write(&file, "first file")?;
    let mut primary = start(cwd, Some(&project));
    primary.open_startup_path(&file);
    primary.checkpoint_workspace();

    let mut second = start(cwd, None);
    assert!(second.explorer.is_none());
    assert!(second.tabs.is_empty());
    assert!(!second.git.visible && !second.consoles.visible);
    second.open_startup_path(&other);
    assert!(second.explorer.is_some());
    second.checkpoint_workspace();

    let explicit = start(cwd, Some(&project));
    assert!(explicit.explorer.is_some());
    assert!(
        explicit.tabs.is_empty(),
        "explicit path opens without restoring tabs"
    );
    drop(primary);
    let third = start(cwd, None);
    assert!(
        third.explorer.is_none(),
        "other instances still hold presence"
    );
    drop((third, second, explicit));

    let restored = start(cwd, None);
    assert_eq!(tab_paths(&restored), [file.canonicalize()?]);
    assert_eq!(
        restored.explorer.expect("original project remains").root,
        project.canonicalize()?
    );
    Ok(())
}

#[test]
fn skips_unavailable_tabs_and_remembers_closing_all_standalone_tabs() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let removed = cwd.join("removed.txt");
    let invalid = cwd.join("invalid.txt");
    let kept = cwd.join("kept.txt");
    for path in [&removed, &invalid, &kept] {
        fs::write(path, "on disk")?;
    }
    let mut app = start(cwd, Some(&removed));
    app.open_startup_path(&invalid);
    app.open_startup_path(&kept);
    app.checkpoint_workspace();
    drop(app);
    fs::remove_file(&removed)?;
    fs::write(&invalid, b"\0")?;

    let mut app = start(cwd, None);
    assert_eq!(tab_paths(&app), [kept.canonicalize()?]);
    assert_eq!(app.active_tab_index(), Some(0));
    key(
        &mut app,
        &Screen::default(),
        KeyCode::F(4),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(app.tabs.is_empty());
    app.checkpoint_workspace();
    drop(app);
    assert!(start(cwd, None).tabs.is_empty());
    Ok(())
}

#[test]
fn migrates_the_previous_last_project_file_when_the_snapshot_is_unreadable() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let project = cwd.join("Proyecto ñ");
    let state = cwd.join("state");
    fs::create_dir(&project)?;
    fs::create_dir(&state)?;
    let path = project.canonicalize()?;
    #[cfg(windows)]
    let legacy_bytes: Vec<u8> = {
        use std::os::windows::ffi::OsStrExt;
        path.as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect()
    };
    #[cfg(unix)]
    let legacy_bytes = {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes()
    };
    let legacy = state.join("last-project");
    fs::write(&legacy, legacy_bytes)?;
    fs::write(state.join("project-session.json"), b"interrupted write")?;
    let mut app = start(cwd, None);
    assert_eq!(app.explorer.as_ref().expect("legacy project").root, path);
    app.checkpoint_workspace();
    drop(app);

    fs::remove_file(&legacy)?;
    let app = start(cwd, None);
    assert_eq!(app.explorer.expect("migrated project").root, path);
    Ok(())
}

fn start(cwd: &Path, path: Option<&Path>) -> App {
    let settings = Settings::at(cwd.join("config"), cwd.join("state"));
    App::start(cwd.to_path_buf(), settings, path)
}

fn tab_paths(app: &App) -> Vec<PathBuf> {
    app.tabs
        .iter()
        .map(|tab| tab.path().to_path_buf())
        .collect()
}
