//! Starts the Flower terminal editor and reports startup or session failures.
//!
//! Argument handling stays here so help and version work without an interactive
//! terminal. The application owns workspace state, and the terminal module
//! owns the input and rendering session.

mod app;
#[cfg(windows)]
mod discord;
mod editor;
mod i18n;
mod lsp;
mod settings;
mod terminal;
mod ui;

use std::{
    env,
    io::{self, IsTerminal},
    path::PathBuf,
    process::ExitCode,
};

const BRAND: &str = "Flower";

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let path = args.next();
    let extra_argument = args.next().is_some();
    if !extra_argument
        && path
            .as_deref()
            .is_some_and(|arg| arg == "--version" || arg == "-V")
    {
        println!("{BRAND} {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let settings = settings::Settings::load();
    let language = settings.preferences.language;
    if extra_argument {
        eprintln!("{}", language.text("cli-usage"));
        return ExitCode::FAILURE;
    }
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
    match run(path.map(PathBuf::from), settings) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{BRAND}: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Prepares the workspace before taking control of the terminal.
///
/// # Errors
///
/// Returns an error if standard input or output is not interactive, the
/// working directory cannot be resolved, or the terminal session fails.
fn run(path: Option<PathBuf>, settings: settings::Settings) -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other(
            settings
                .preferences
                .language
                .text("cli-interactive")
                .into_owned(),
        ));
    }
    let mut app = app::App::start(env::current_dir()?, settings, path.as_deref());
    let result = terminal::run(&mut app);
    if app.should_exit {
        app.checkpoint_workspace();
    }
    result
}
