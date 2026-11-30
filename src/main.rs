//! Starts the Noria terminal editor and reports startup or session failures.

mod app;
mod editor;
mod i18n;
mod settings;
mod terminal;
mod ui;

use std::{env, io, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let settings = settings::Settings::load();
    let language = settings.language;
    let mut args = env::args_os().skip(1);
    let path = args.next();
    if path
        .as_deref()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        println!(
            "{}\n\n{}",
            language.text("app-name"),
            language.text("cli-usage")
        );
        return ExitCode::SUCCESS;
    }
    if args.next().is_some() {
        eprintln!("{}", language.text("cli-usage"));
        return ExitCode::FAILURE;
    }

    match run(path.map(PathBuf::from), settings) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Noria: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Prepares the workspace before taking control of the terminal.
fn run(path: Option<PathBuf>, settings: settings::Settings) -> io::Result<()> {
    let mut app = app::App::new(env::current_dir()?);
    app.settings = settings;
    if let Some(path) = path {
        app.open_startup_path(&path);
    }
    terminal::run(&mut app)
}
