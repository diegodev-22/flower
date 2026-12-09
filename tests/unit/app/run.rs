//! Exercises the Run menu with actual processes in the integrated terminal.

use std::{
    fs, io, thread,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};

use super::{App, Menu, MenuItem, Settings, click, key, menu_target, render, screen_contains};
use crate::app::run::RunAction;

#[test]
fn run_menu_compiles_the_saved_active_file_and_accepts_terminal_input() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path();
    let source = root.join("hello & world.rs");
    fs::write(
        &source,
        "fn main() {\n\
            println!(\"READY FOR INPUT\");\n\
            let mut input = String::new();\n\
            std::io::stdin().read_line(&mut input).unwrap();\n\
            println!(\"RESULT: {}\", input.trim());\n\
        }\n",
    )?;
    let settings = Settings::at(root.join("config"), root.join("state"));
    let mut app = App::start(root.to_path_buf(), settings, Some(&source));
    let mut terminal = Terminal::new(TestBackend::new(110, 35)).expect("test backend initializes");

    let screen = render(&mut terminal, &mut app);
    app.handle(Event::Paste("// unsaved\n".into()), &screen);
    choose(&mut terminal, &mut app, RunAction::File);
    render(&mut terminal, &mut app);
    assert!(app.consoles.sessions.is_empty());
    assert!(
        app.status()
            .expect("run asks to save modified source")
            .render(app.language())
            .contains("Save hello & world.rs before running")
    );
    key(&mut app, &screen, KeyCode::Char('s'), KeyModifiers::CONTROL);

    choose(&mut terminal, &mut app, RunAction::File);
    render(&mut terminal, &mut app);
    wait_for(&mut app, |console| {
        console.screen().contents().contains("READY FOR INPUT")
    });
    let screen = render(&mut terminal, &mut app);
    app.handle(Event::Paste("sample".into()), &screen);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    wait_for(&mut app, |console| {
        console.screen().contents().contains("RESULT: sample")
    });
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "RESULT: sample"));
    assert_eq!(
        fs::read_dir(root)?
            .filter_map(Result::ok)
            .filter(|entry| {
                matches!(
                    entry.path().extension().and_then(|ext| ext.to_str()),
                    Some("exe" | "obj")
                )
            })
            .count(),
        0
    );
    Ok(())
}

#[test]
fn project_run_uses_the_configured_command_and_reruns_and_stops_its_own_session() -> io::Result<()>
{
    let fixture = tempfile::tempdir()?;
    let root = fixture.path().join("project space");
    fs::create_dir_all(root.join(".flower"))?;
    fs::write(root.join("marker"), "PROJECT WORKING DIRECTORY\n")?;
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        (
            "powershell",
            &[
                "-NoProfile",
                "-Command",
                "Get-Content -LiteralPath marker; [Console]::ReadLine()",
            ],
        )
    } else {
        ("sh", &["-c", "cat marker; read value"])
    };
    let config = serde_json::json!({"run": {"program": program, "args": args}});
    fs::write(root.join(".flower/run.json"), format!("\u{feff}{config}"))?;
    let settings = Settings::at(fixture.path().join("config"), fixture.path().join("state"));
    let mut app = App::start(root.clone(), settings, Some(&root));
    let mut terminal = Terminal::new(TestBackend::new(110, 35)).expect("test backend initializes");
    app.launch_console(false, None);
    let shell = app.consoles.sessions[0].number;

    choose(&mut terminal, &mut app, RunAction::Project);
    render(&mut terminal, &mut app);
    wait_for(&mut app, |console| {
        console
            .screen()
            .contents()
            .contains("PROJECT WORKING DIRECTORY")
    });
    let first = app.consoles.sessions[1].number;
    choose(&mut terminal, &mut app, RunAction::Rerun);
    assert_eq!(app.consoles.sessions.len(), 2);
    assert_ne!(app.consoles.sessions[1].number, first);
    render(&mut terminal, &mut app);
    wait_for(&mut app, |console| {
        console
            .screen()
            .contents()
            .contains("PROJECT WORKING DIRECTORY")
    });
    choose(&mut terminal, &mut app, RunAction::Stop);
    wait_for(&mut app, |console| console.exit.is_some());
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "PROJECT WORKING DIRECTORY"));
    assert_eq!(app.consoles.sessions[0].number, shell);
    assert!(app.consoles.sessions[0].console.exit.is_none());
    Ok(())
}

fn choose(terminal: &mut Terminal<TestBackend>, app: &mut App, action: RunAction) {
    let screen = render(terminal, app);
    click(app, &screen, menu_target(&screen, Menu::Run));
    let screen = render(terminal, app);
    let row = screen
        .menu_rows
        .iter()
        .find(|(item, _)| *item == MenuItem::Run(action))
        .expect("Run action is visible")
        .1;
    click(app, &screen, row);
}

fn wait_for(app: &mut App, ready: impl Fn(&crate::terminal::console::Console) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        app.consoles.drain();
        let session = app
            .consoles
            .sessions
            .last()
            .expect("execution session exists");
        if ready(&session.console) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "terminal contents: {}",
            session.console.screen().contents()
        );
        thread::sleep(Duration::from_millis(10));
    }
}
