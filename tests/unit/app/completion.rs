//! Exercises Rust completion through editor events with a real language server.

use std::{
    fs, io, thread,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};

use super::{App, key, render, screen_contains};

#[test]
#[ignore = "requires rust-analyzer and rust-src on the local Rust toolchain"]
fn completes_unsaved_rust_text_with_the_local_server() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    fs::write(
        folder.path().join("Cargo.toml"),
        "[package]\nname = \"completion_fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )?;
    let src = folder.path().join("src");
    fs::create_dir(&src)?;
    let file = src.join("lib.rs");
    fs::write(&file, "struct Sample { result_value: u32 }\n")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&file);
    let mut terminal = Terminal::new(TestBackend::new(100, 25)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::End, KeyModifiers::CONTROL);
    app.handle(
        Event::Paste("fn demo(sample: Sample) { let _ = sample.res".to_owned()),
        &screen,
    );
    key(&mut app, &screen, KeyCode::Char(' '), KeyModifiers::CONTROL);
    let deadline = Instant::now() + Duration::from_secs(35);
    while app.completion_busy() {
        app.poll_completion();
        assert!(Instant::now() < deadline, "rust-analyzer did not respond");
        thread::sleep(Duration::from_millis(10));
    }
    let screen = render(&mut terminal, &mut app);
    assert!(
        app.completion_choices()
            .is_some_and(|(items, _)| { items.iter().any(|item| item.label == "result_value") }),
        "rust-analyzer completion was not displayed: {:?}",
        app.status
            .as_ref()
            .map(|status| status.render(app.language())),
    );
    assert!(screen_contains(&terminal, "result_value"));
    key(&mut app, &screen, KeyCode::Tab, KeyModifiers::NONE);
    assert!(
        app.active_tab()
            .expect("Rust file open")
            .document
            .buffer
            .as_str()
            .ends_with("sample.result_value")
    );
    assert_eq!(
        fs::read_to_string(file)?,
        "struct Sample { result_value: u32 }\n"
    );
    Ok(())
}
