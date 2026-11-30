//! Owns terminal setup, cleanup, and the input/render loop.
//!
//! A session guard records each attempted setup step. Cleanup still runs if
//! a later setup step, input read, or render fails.

use std::{
    io::{self, IsTerminal, Stdout},
    time::{Duration, Instant},
};

#[cfg(not(windows))]
use crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use crossterm::{
    cursor::Show,
    event::{
        self, DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture,
        Event, MouseEventKind,
    },
    execute,
    terminal::{
        EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
        is_raw_mode_enabled,
    },
};
use ratatui::{Terminal, backend::CrosstermBackend};

use crate::{app::App, ui};

const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// Runs the editor in a real terminal and restores the shell before returning.
pub(crate) fn run(app: &mut App) -> io::Result<()> {
    let mut stdout = io::stdout();
    if !io::stdin().is_terminal() || !stdout.is_terminal() {
        return Err(io::Error::other(
            app.language().text("cli-interactive").into_owned(),
        ));
    }

    let mut session = Session::default();
    session.enter(&mut stdout)?;
    let result = drive(app, stdout);
    result.and(session.restore())
}

fn drive(app: &mut App, stdout: Stdout) -> io::Result<()> {
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;
    let mut next_refresh = Instant::now() + REFRESH_INTERVAL;
    let mut screen = ui::Screen::default();
    let mut redraw = true;
    while !app.should_exit {
        if Instant::now() >= next_refresh {
            app.refresh();
            next_refresh = Instant::now() + REFRESH_INTERVAL;
            redraw = true;
        }
        if redraw {
            terminal.draw(|frame| screen = ui::draw(frame, app))?;
            redraw = false;
        }
        if event::poll(next_refresh.saturating_duration_since(Instant::now()))? {
            let input = event::read()?;
            // Mouse reporting includes motion even when no control is active.
            if !matches!(&input, Event::Mouse(mouse) if mouse.kind == MouseEventKind::Moved) {
                app.handle(input, &screen);
                redraw = true;
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct Session {
    alternate: bool,
    mouse: bool,
    raw: bool,
    focus: bool,
    #[cfg(not(windows))]
    paste: bool,
}

impl Session {
    fn enter(&mut self, stdout: &mut Stdout) -> io::Result<()> {
        let needs_raw_mode = !is_raw_mode_enabled()?;
        self.alternate = true;
        execute!(stdout, EnterAlternateScreen)?;

        // Crossterm's Windows mouse capture saves the existing console input
        // mode. Enable it before raw mode so cleanup restores the original mode.
        self.mouse = true;
        execute!(stdout, EnableMouseCapture)?;
        if needs_raw_mode {
            self.raw = true;
            enable_raw_mode()?;
        }
        self.focus = true;
        execute!(stdout, EnableFocusChange)?;
        #[cfg(not(windows))]
        {
            // Windows uses console input records rather than bracketed paste.
            self.paste = true;
            execute!(stdout, EnableBracketedPaste)?;
        }
        Ok(())
    }

    /// Attempts every cleanup step, returning the first error if any fail.
    fn restore(&mut self) -> io::Result<()> {
        let mut stdout = io::stdout();
        let mut result = Ok(());
        #[cfg(not(windows))]
        if std::mem::take(&mut self.paste) {
            result = result.and(execute!(stdout, DisableBracketedPaste));
        }
        if std::mem::take(&mut self.focus) {
            result = result.and(execute!(stdout, DisableFocusChange));
        }
        if std::mem::take(&mut self.raw) {
            result = result.and(disable_raw_mode());
        }
        if std::mem::take(&mut self.mouse) {
            result = result.and(execute!(stdout, DisableMouseCapture));
        }
        if std::mem::take(&mut self.alternate) {
            result = result.and(execute!(stdout, Show));
            result = result.and(execute!(stdout, LeaveAlternateScreen));
        }
        result
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}
