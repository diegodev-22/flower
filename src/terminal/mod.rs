//! Owns terminal setup, cleanup, and the input/render loop.
//!
//! A session guard records each attempted setup step. Cleanup still runs if
//! a later setup step, input read, or render fails.
//! The event loop combines input with background updates and redraws the
//! workbench when state changes.

pub(crate) mod console;
mod file_dialog;
mod graphics;
#[cfg(windows)]
mod tab_title;
#[cfg(windows)]
mod transparency;

use std::{
    io::{self, BufWriter, Stdout, Write},
    time::{Duration, Instant},
};

#[cfg(not(windows))]
use crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use crossterm::{
    cursor::Show,
    event::{self, DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture},
    execute,
    terminal::{
        EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
        is_raw_mode_enabled,
    },
};
#[cfg(windows)]
use ratatui::style::Color;
use ratatui::{Terminal, backend::CrosstermBackend};

#[cfg(windows)]
use crate::{app::Overlay, i18n::Message};

use crate::{
    app::{App, Command},
    ui,
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(1);
const PREFERENCES_POLL_INTERVAL: Duration = Duration::from_millis(80);
const EDIT_IDLE: Duration = Duration::from_millis(45);
const SYNTAX_POLL_INTERVAL: Duration = Duration::from_millis(12);
const SELECTION_SCROLL_INTERVAL: Duration = Duration::from_millis(45);
const PANEL_POLL_INTERVAL: Duration = Duration::from_millis(20);
// Windows Terminal debounces settings reloads before it can resolve a new profile.
#[cfg(windows)]
const TERMINAL_PROFILE_RELOAD: Duration = Duration::from_millis(300);

/// Runs the editor in a real terminal and restores the shell before returning.
///
/// # Errors
///
/// Returns an I/O error if setup, the event loop, or restoration fails.
/// Restoration is attempted after an event-loop error as well.
pub(crate) fn run(app: &mut App) -> io::Result<()> {
    let mut stdout = io::stdout();
    let mut session = Session {
        // Older Ghostty releases need the explicit default shape to reset it.
        pointer_reset: match std::env::var("TERM").as_deref() {
            Ok("xterm-ghostty") => Some("\x1b]22;default\x1b\\"),
            Ok("xterm-kitty" | "foot" | "foot-extra") => Some("\x1b]22;\x1b\\"),
            _ => None,
        },
        ..Session::default()
    };
    session.enter(&mut stdout)?;
    #[cfg(windows)]
    let mut presence = crate::discord::Presence::default();
    let result = drive(
        app,
        stdout,
        &mut session,
        #[cfg(windows)]
        &mut presence,
    );
    result.and(session.restore())
}

/// Runs the event loop until the editor exits or terminal I/O fails.
///
/// Background deadlines allow refreshes and worker results to redraw the
/// workbench even when the user is not typing.
fn drive(
    app: &mut App,
    mut stdout: Stdout,
    session: &mut Session,
    #[cfg(windows)] presence: &mut crate::discord::Presence,
) -> io::Result<()> {
    // The backend flushes at frame boundaries; batch its small escape sequences.
    let output = BufWriter::new(stdout.lock());
    let mut terminal = Some(Terminal::new(CrosstermBackend::new(output))?);
    let mut graphics = graphics::SixelImages::for_terminal();
    #[cfg(windows)]
    let mut tab_title = tab_title::TabTitle::new();
    #[cfg(windows)]
    let transparency = transparency::Transparency::detect();
    #[cfg(windows)]
    let mut open_flower_tab_at = None;
    let mut terminal_height = terminal
        .as_mut()
        .expect("the terminal is active")
        .size()?
        .height;
    let mut next_refresh = Instant::now() + REFRESH_INTERVAL;
    let mut next_preferences_sync = Instant::now() + PREFERENCES_POLL_INTERVAL;
    let mut edit_idle_until = Instant::now();
    let mut selection_scroll = None;
    let mut screen = ui::Screen::default();
    let mut redraw = true;
    while !app.should_exit {
        let now = Instant::now();
        #[cfg(windows)]
        if open_flower_tab_at.is_some_and(|deadline| now >= deadline) {
            open_flower_tab_at = None;
            let startup = app
                .explorer
                .as_ref()
                .map(|explorer| explorer.root.as_path())
                .or_else(|| app.active_tab().map(crate::app::Tab::path));
            if let Err(error) = transparency.open_tab(app.path_picker_directory(), startup) {
                app.set_status(Some(Message::error(
                    "status-terminal-transparency-open-error",
                    error,
                )));
                redraw = true;
            }
        }
        let refresh_due = now >= next_refresh;
        redraw |= app.consoles.drain() | app.poll_source_control();
        redraw |= app.git.hover.poll(now);
        redraw |= app.poll_completion();
        redraw |= app.poll_project_search(now);
        redraw |= app.poll_document_find(now);
        if refresh_due {
            app.refresh();
            app.checkpoint_workspace();
            next_refresh = Instant::now() + REFRESH_INTERVAL;
            redraw = true;
        }
        if now >= next_preferences_sync {
            redraw |= app.sync_preferences(false);
            next_preferences_sync = now + PREFERENCES_POLL_INTERVAL;
        }
        #[cfg(windows)]
        presence.update(
            app.settings
                .preferences
                .discord_presence
                .then(|| app.language()),
            app.discord_file_name(),
            now,
        );
        if selection_scroll.is_some_and(|deadline| now >= deadline) {
            redraw |= app.scroll_text_selection(&screen);
            selection_scroll = Some(now + SELECTION_SCROLL_INTERVAL);
        }
        let edits_ready = now >= edit_idle_until;
        redraw |= app.expire_status(now);
        redraw |= app.git.expire_notice(now);
        redraw |= app.update_panel_visibility(now);
        redraw |= app.update_images();
        redraw |= graphics.poll();
        redraw |= app.update_syntax(edits_ready, terminal_height);
        redraw |= app.update_line_markers(now, edits_ready);
        if redraw {
            #[cfg(windows)]
            tab_title.update(
                app.explorer
                    .as_ref()
                    .map(|explorer| explorer.root.as_path()),
            );
            let active_terminal = terminal.as_mut().expect("the terminal is active");
            #[cfg(windows)]
            let background = transparency
                .dedicated_tab
                .then(|| ui::canvas_background(app));
            #[cfg(windows)]
            if let Some(background) = background {
                session.set_canvas_background(
                    active_terminal.backend_mut(),
                    background,
                    refresh_due,
                )?;
            }
            active_terminal.draw(|frame| {
                screen = ui::draw(
                    frame,
                    app,
                    session.pointer_reset.is_none(),
                    graphics.enabled(),
                );
                #[cfg(windows)]
                if let Some(background) = background {
                    ui::blend_canvas(frame.buffer_mut(), background);
                }
                graphics.draw(frame.buffer_mut(), &screen.image_views, app.language());
            })?;
            app.update_commit_hover(&screen, Instant::now());
            session.set_resize_pointer(active_terminal.backend_mut(), screen.resize_pointer)?;
            redraw = false;
        }
        if app.selection_edge(&screen).is_some() {
            selection_scroll.get_or_insert_with(|| Instant::now() + SELECTION_SCROLL_INTERVAL);
        } else {
            selection_scroll = None;
        }
        let deadline = [
            Some(next_refresh),
            Some(next_preferences_sync),
            #[cfg(windows)]
            open_flower_tab_at,
            app.syntax_busy().then(|| now + SYNTAX_POLL_INTERVAL),
            (!edits_ready).then_some(edit_idle_until),
            selection_scroll,
            app.completion_deadline(),
            app.git.hover.deadline(),
            app.git.notice_deadline(),
            app.search.deadline(),
            app.document_find_deadline(),
            app.status_deadline(),
            app.panel_visibility_deadline(now),
            (!app.consoles.sessions.is_empty()
                || app.git.needs_poll()
                || app.git.hover.needs_poll()
                || app.search.needs_poll()
                || app.document_find_busy()
                || app.images_busy()
                || graphics.busy()
                || app.completion_busy()
                || app.line_markers_busy())
            .then(|| now + PANEL_POLL_INTERVAL),
        ]
        .into_iter()
        .flatten()
        .fold(next_refresh, Instant::min);
        if event::poll(deadline.saturating_duration_since(Instant::now()))? {
            let previous = app
                .active_tab_index()
                .zip(app.active_text().map(|tab| tab.document.buffer.revision()));
            let event = event::read()?;
            if let event::Event::Resize(_, height) = event {
                terminal_height = height;
            }
            #[cfg(windows)]
            let was_general = matches!(app.overlay, Overlay::General(_));
            redraw = app.handle(event, &screen);
            #[cfg(windows)]
            {
                if !was_general
                    && let Overlay::General(draft) = &mut app.overlay
                    && let Some(percent) = transparency.current()
                {
                    draft.load_transparency(percent);
                }
                if let Some(percent) = app.terminal_transparency_request.take() {
                    open_flower_tab_at = None;
                    match transparency.apply(percent) {
                        Ok(written) if percent > 0 && !transparency.dedicated_tab => {
                            let now = Instant::now();
                            open_flower_tab_at = Some(if written {
                                now + TERMINAL_PROFILE_RELOAD
                            } else {
                                now
                            });
                            app.set_status(Some(Message::new(
                                "status-terminal-transparency-opening",
                            )));
                        }
                        Ok(_) => {}
                        Err(error) => app.set_status(Some(Message::error(
                            "status-terminal-transparency-error",
                            error,
                        ))),
                    }
                }
            }
            if let Some((index, revision)) = previous
                && app.active_tab_index() == Some(index)
                && app
                    .active_text()
                    .is_some_and(|tab| tab.document.buffer.revision() != revision)
            {
                // Draw the edit first, then wait for a pause before parsing or polling files.
                edit_idle_until = Instant::now() + EDIT_IDLE;
                next_refresh = next_refresh.max(edit_idle_until);
                app.refresh_project_search();
            }
            if let Some(command) = app.take_path_picker_request() {
                let directory = app.path_picker_directory().to_path_buf();
                let title_key = match command {
                    Command::OpenFile => "command-open-file",
                    Command::OpenFolder => "command-open-folder",
                    _ => unreachable!("only path commands can request the native picker"),
                };
                let title = app.language().text(title_key).into_owned();
                let mut active_terminal = terminal.take().expect("the terminal is active");
                active_terminal.flush()?;
                drop(active_terminal);
                session.restore()?;
                if let Some(path) = file_dialog::pick_path(command, &directory, &title) {
                    app.accept_path_picker_selection(command, path);
                }
                session.enter(&mut stdout)?;
                let output = BufWriter::new(stdout.lock());
                let resumed = Terminal::new(CrosstermBackend::new(output))?;
                terminal_height = resumed.size()?.height;
                terminal = Some(resumed);
                next_refresh = Instant::now() + REFRESH_INTERVAL;
                redraw = true;
            }
        }
    }
    Ok(())
}

/// Tracks which terminal modes must be restored after full or partial setup.
///
/// Flags are set before issuing mode changes so cleanup still tries to
/// restore a mode if a terminal write fails after partially taking effect.
#[derive(Default)]
struct Session {
    alternate: bool,
    mouse: bool,
    raw: bool,
    focus: bool,
    pointer_reset: Option<&'static str>,
    resize_pointer: bool,
    #[cfg(windows)]
    canvas_background: Option<[u8; 3]>,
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

    /// Sends OSC 22 only when a compatible terminal needs a different pointer.
    fn set_resize_pointer(&mut self, output: &mut impl Write, resize: bool) -> io::Result<()> {
        let Some(reset) = self.pointer_reset.filter(|_| self.resize_pointer != resize) else {
            return Ok(());
        };
        let sequence = if resize {
            "\x1b]22;ew-resize\x1b\\"
        } else {
            reset
        };
        // Record the change before enabling it so a failed write still triggers cleanup.
        self.resize_pointer |= resize;
        output.write_all(sequence.as_bytes())?;
        output.flush()?;
        self.resize_pointer = resize;
        Ok(())
    }

    /// Sets the host's default background to match the theme in a dedicated tab.
    ///
    /// Windows Terminal blends its default background while keeping explicitly
    /// painted cells opaque. Its live settings reload can reset OSC 11, so
    /// regular refreshes reassert a fixed theme's color. OSC 111 restores
    /// the profile color on cleanup.
    #[cfg(windows)]
    fn set_canvas_background(
        &mut self,
        output: &mut impl Write,
        color: Color,
        refresh: bool,
    ) -> io::Result<()> {
        let next = match color {
            Color::Rgb(red, green, blue) => Some([red, green, blue]),
            _ => None,
        };
        if self.canvas_background == next && (!refresh || next.is_none()) {
            return Ok(());
        }
        if let Some([red, green, blue]) = next {
            // Record the change before writing so a partial write still triggers cleanup.
            self.canvas_background = next;
            write!(output, "\x1b]11;#{red:02x}{green:02x}{blue:02x}\x1b\\")?;
        } else {
            output.write_all(b"\x1b]111\x1b\\")?;
        }
        output.flush()?;
        self.canvas_background = next;
        Ok(())
    }

    /// Attempts every cleanup step, returning the first error if any fail.
    fn restore(&mut self) -> io::Result<()> {
        let mut stdout = io::stdout();
        let mut result = self.set_resize_pointer(&mut stdout, false);
        #[cfg(windows)]
        {
            result = result.and(self.set_canvas_background(&mut stdout, Color::Reset, false));
        }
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
