//! Exercises local templates and language-server completion through editor input.
//!
//! Template and unavailable-language cases run without external servers.
//! Tests that need installed language servers are opt-in.

use std::{
    fs, io, thread,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};

use super::{App, key, render, screen_contains};

#[test]
fn distinguishes_other_languages_from_rust_files_outside_cargo() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let mut app = App::new(folder.path().to_path_buf());
    let mut terminal = Terminal::new(TestBackend::new(100, 25)).expect("test backend initializes");
    for (name, notice) in [
        ("example.txt", "No language server for this file type."),
        ("example.rs", "Smart suggestions need Cargo.toml."),
    ] {
        let file = folder.path().join(name);
        fs::write(&file, "value.member")?;
        app.open_startup_path(&file);
        let screen = render(&mut terminal, &mut app);
        key(&mut app, &screen, KeyCode::End, KeyModifiers::NONE);
        key(&mut app, &screen, KeyCode::F(4), KeyModifiers::NONE);
        assert_eq!(
            app.status()
                .expect("completion notice")
                .render(app.language()),
            notice
        );
        assert!(!app.completion_busy());
    }
    Ok(())
}

#[test]
fn offers_templates_from_the_keyboard_and_while_typing_without_cargo() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("standalone.rs");
    fs::write(&file, "fn demo() {\r\n    \r\n}")?;
    let mut app = App::new(folder.path().to_path_buf());
    app.open_startup_path(&file);
    let mut terminal = Terminal::new(TestBackend::new(100, 25)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    assert!(!screen_contains(&terminal, "Suggest"));
    key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::End, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::F(4), KeyModifiers::NONE);
    let choices = app.completion_choices().expect("local templates").0;
    assert_eq!(choices.len(), 3);
    assert!(
        choices
            .iter()
            .any(|item| item.label().starts_with("const "))
    );
    assert!(!app.completion_busy());
    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char('f'), KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char('o'), KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "for item in iterable"));
    key(&mut app, &screen, KeyCode::Tab, KeyModifiers::NONE);
    let buffer = &app.active_text().expect("open Rust file").document.buffer;
    assert_eq!(buffer.selected_text(), Some("item"));
    assert_eq!(
        buffer.as_str(),
        "fn demo() {\r\n    for item in iterable {\r\n        \r\n    }\r\n}"
    );
    key(&mut app, &screen, KeyCode::Char('z'), KeyModifiers::CONTROL);
    let buffer = &app.active_text().expect("open Rust file").document.buffer;
    assert_eq!(buffer.as_str(), "fn demo() {\r\n    fo\r\n}");
    key(&mut app, &screen, KeyCode::Char('r'), KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert!(app.completion_choices().is_some());
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    let buffer = &app.active_text().expect("open Rust file").document.buffer;
    assert_eq!(buffer.as_str(), "fn demo() {\r\n    for\r\n    \r\n}");
    Ok(())
}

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
        Event::Paste("fn demo(sample: Sample) { let _ = sample".to_owned()),
        &screen,
    );
    for character in ['.', 'r', 'e', 's'] {
        key(
            &mut app,
            &screen,
            KeyCode::Char(character),
            KeyModifiers::NONE,
        );
    }
    assert!(
        app.completion_deadline().is_some(),
        "typing schedules the first request"
    );
    assert!(!app.completion_busy());
    wait_for_completion(&mut app);
    let screen = render(&mut terminal, &mut app);
    assert!(
        app.completion_choices()
            .is_some_and(|(items, _)| { items.iter().any(|item| item.label() == "result_value") }),
        "rust-analyzer completion was not displayed: {:?}",
        app.status().map(|status| status.render(app.language())),
    );
    assert!(screen_contains(&terminal, "result_value"));
    key(&mut app, &screen, KeyCode::Tab, KeyModifiers::NONE);
    assert!(
        app.active_text()
            .expect("Rust file open")
            .document
            .buffer
            .as_str()
            .ends_with("sample.result_value")
    );

    app.handle(
        Event::Paste(
            ";\n}\nstruct Other { next_value: u64 }\nfn other(value: Other) { let _ = value"
                .to_owned(),
        ),
        &screen,
    );
    key(&mut app, &screen, KeyCode::Char('.'), KeyModifiers::NONE);
    assert!(app.completion_deadline().is_some());
    key(&mut app, &screen, KeyCode::Left, KeyModifiers::NONE);
    assert!(
        app.completion_deadline().is_none(),
        "moving the caret cancels the request"
    );
    key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char('n'), KeyModifiers::NONE);
    wait_for_completion(&mut app);
    let screen = render(&mut terminal, &mut app);
    assert!(
        app.completion_choices()
            .is_some_and(|(items, _)| { items.iter().any(|item| item.label() == "next_value") })
    );
    key(&mut app, &screen, KeyCode::Tab, KeyModifiers::NONE);
    assert!(
        app.active_text()
            .expect("Rust file open")
            .document
            .buffer
            .as_str()
            .ends_with("value.next_value")
    );
    assert_eq!(
        fs::read_to_string(file)?,
        "struct Sample { result_value: u32 }\n"
    );
    Ok(())
}

fn wait_for_completion(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(35);
    while app.completion_busy() || app.completion_deadline().is_some() {
        app.poll_completion();
        assert!(Instant::now() < deadline, "rust-analyzer did not respond");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "requires typescript-language-server and TypeScript"]
fn completes_javascript_and_typescript_with_the_local_server() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    fs::write(
        folder.path().join("tsconfig.json"),
        r#"{"compilerOptions":{"allowJs":true}}"#,
    )?;
    for extension in ["ts", "js"] {
        let file = folder.path().join(format!("example.{extension}"));
        fs::write(&file, "const item = { result_value: 1 };\nitem.res")?;
        check_server_completion(&file, "result_value")?;
    }
    Ok(())
}

#[test]
#[ignore = "requires pyright-langserver"]
fn completes_python_with_the_local_server() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("example.py");
    fs::write(&file, "message = 'hello'\nmessage.uppe")?;
    check_server_completion(&file, "upper")
}

#[test]
#[ignore = "requires clangd"]
fn completes_c_and_cpp_with_clangd() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    for (name, source) in [
        (
            "example.c",
            "struct Data { int result_value; };\nvoid demo(struct Data item) { item.res",
        ),
        (
            "example.cpp",
            "struct Data { int result_value; };\nvoid demo(Data item) { item.res",
        ),
    ] {
        let file = folder.path().join(name);
        fs::write(&file, source)?;
        check_server_completion(&file, "result_value")?;
    }
    Ok(())
}

#[test]
#[ignore = "requires Eclipse JDT LS and a compatible JDK"]
fn completes_java_with_jdtls() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("Example.java");
    fs::write(
        &file,
        "class Example { void demo(String value) { value.subst",
    )?;
    check_server_completion(&file, "substring")
}

#[test]
#[ignore = "requires csharp-ls and the .NET SDK"]
fn completes_csharp_with_roslyn() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    fs::write(
        folder.path().join("Fixture.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup></Project>",
    )?;
    let file = folder.path().join("Example.cs");
    fs::write(
        &file,
        "class Example { void Demo(string value) { value.Subst",
    )?;
    check_server_completion(&file, "Substring")
}

fn check_server_completion(file: &std::path::Path, expected: &str) -> io::Result<()> {
    let mut app = App::new(file.parent().expect("fixture parent").to_path_buf());
    app.open_startup_path(file);
    let mut terminal = Terminal::new(TestBackend::new(105, 25)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::End, KeyModifiers::CONTROL);
    key(&mut app, &screen, KeyCode::F(4), KeyModifiers::NONE);
    wait_for_completion(&mut app);
    let screen = render(&mut terminal, &mut app);
    let (items, _) = app.completion_choices().unwrap_or_else(|| {
        panic!(
            "missing completions for {}: {:?}",
            file.display(),
            app.status().map(|notice| notice.render(app.language()))
        );
    });
    let index = items
        .iter()
        .position(|item| {
            let label = item.label().trim();
            label == expected
                || label
                    .strip_prefix(expected)
                    .is_some_and(|suffix| suffix.starts_with(['(', ' ']))
        })
        .unwrap_or_else(|| {
            panic!(
                "missing {expected}: {:?}",
                items.iter().map(|item| item.label()).collect::<Vec<_>>()
            );
        });
    for _ in 0..index {
        key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    }
    key(&mut app, &screen, KeyCode::Tab, KeyModifiers::NONE);
    let buffer = &app
        .active_text()
        .expect("file remains open")
        .document
        .buffer;
    assert!(buffer.as_str().contains(&format!(".{expected}")));
    Ok(())
}
