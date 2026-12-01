//! Exercises reopening projects with isolated, on-disk user state.

use std::{fs, io, path::Path};

use crossterm::event::{Event, KeyCode, KeyModifiers};

use super::{App, Screen, Settings, key};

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

    let app = start(None);
    assert_eq!(root(&app), Some(project.canonicalize()?.as_path()));

    let app = start(Some(Path::new("file.txt")));
    assert!(app.explorer.is_none());
    assert_eq!(
        app.active_tab()
            .expect("explicit file opened")
            .document
            .buffer
            .as_str(),
        "standalone file",
    );
    assert_eq!(root(&start(None)), Some(project.canonicalize()?.as_path()));

    let app = start(Some(Path::new("other")));
    assert_eq!(root(&app), Some(other.canonicalize()?.as_path()));
    assert_eq!(root(&start(None)), Some(other.canonicalize()?.as_path()));
    Ok(())
}

#[test]
fn starts_without_a_project_when_the_saved_folder_is_missing() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let project = cwd.join("removed");
    fs::create_dir(&project)?;
    let settings = || Settings::at(cwd.join("config"), cwd.join("state"));
    let app = App::start(cwd.to_path_buf(), settings(), Some(&project));
    assert!(app.explorer.is_some());
    fs::remove_dir(&project)?;

    let app = App::start(cwd.to_path_buf(), settings(), None);
    assert!(app.explorer.is_none());
    assert!(
        app.status
            .as_ref()
            .expect("project restore error")
            .render(app.language())
            .starts_with("Could not reopen the last project")
    );
    Ok(())
}

fn root(app: &App) -> Option<&Path> {
    app.explorer
        .as_ref()
        .map(|explorer| explorer.root.as_path())
}
