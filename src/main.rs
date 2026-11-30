//! Starts the Noria terminal editor and reports startup or session failures.

mod app;
mod editor;
mod terminal;
mod ui;

use std::{env, io, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let path = args.next();
    if path
        .as_deref()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        println!("Noria terminal editor\n\nUsage: noria [FILE | FOLDER]");
        return ExitCode::SUCCESS;
    }
    if args.next().is_some() {
        eprintln!("Usage: noria [FILE | FOLDER]");
        return ExitCode::FAILURE;
    }

    match run(path.map(PathBuf::from)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Noria: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Prepares the workspace before taking control of the terminal.
fn run(path: Option<PathBuf>) -> io::Result<()> {
    let mut app = app::App::new(env::current_dir()?);
    if let Some(path) = path {
        app.open_startup_path(&path);
    }
    terminal::run(&mut app)
}
