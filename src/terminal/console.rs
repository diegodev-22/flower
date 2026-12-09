//! Hosts an isolated shell or command in a pseudoterminal.
//!
//! Dedicated I/O threads keep pipe reads and writes out of the workbench event
//! loop. The screen parser runs on the workbench thread so rendering sees a
//! consistent grid. Child output never goes straight to the host terminal.
//! The caller renders the virtual screen and decides which console receives
//! input; each console owns its own process and scrollback.

#[cfg(windows)]
pub(crate) mod job;

use std::{
    io::{self, Read, Write},
    num::NonZeroU16,
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use vt100::{MouseProtocolEncoding, MouseProtocolMode};

const OUTPUT_CHUNK: usize = 8192;
const SCROLLBACK_ROWS: usize = 2000;

/// An interactive process and its terminal screen, including bounded scrollback.
pub(crate) struct Console {
    child: Box<dyn Child + Send + Sync>,
    #[cfg(windows)]
    job: Option<job::Job>,
    master: Box<dyn MasterPty + Send>,
    output: Receiver<Vec<u8>>,
    input: SyncSender<Vec<u8>>,
    parser: vt100::Parser<Replies>,
    pub(crate) exit: Option<String>,
}

impl Console {
    /// Opens a shell, or runs the given executable with arguments, in `cwd`.
    ///
    /// # Errors
    ///
    /// Returns an error if the PTY, I/O workers, or child process cannot start.
    pub(crate) fn spawn(cwd: &Path, command: Option<(&str, &[&str])>) -> io::Result<Self> {
        let command = command.map_or_else(shell, |(program, args)| {
            let mut command = CommandBuilder::new(program);
            command.args(args);
            command
        });
        Self::spawn_command(cwd, command)
    }

    /// Starts a prepared command in a PTY, retaining its native arguments and environment.
    ///
    /// # Errors
    ///
    /// Returns an error if the PTY, I/O workers, or child process cannot start.
    pub(crate) fn spawn_command(cwd: &Path, mut command: CommandBuilder) -> io::Result<Self> {
        #[cfg(windows)]
        command.cwd(shell_directory(cwd).as_ref());
        #[cfg(not(windows))]
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let size = PtySize::default();
        let pair = native_pty_system()
            .openpty(size)
            .map_err(io::Error::other)?;
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let mut writer = pair.master.take_writer().map_err(io::Error::other)?;
        let (send, output) = mpsc::sync_channel(16);
        thread::Builder::new().spawn(move || {
            let mut bytes = [0; OUTPUT_CHUNK];
            let mut connected = true;
            while let Ok(length @ 1..) = reader.read(&mut bytes) {
                if connected {
                    // ConPTY may still write while its last handle is closing.
                    connected = send.send(bytes[..length].to_vec()).is_ok();
                }
            }
        })?;
        let (input, receive) = mpsc::sync_channel::<Vec<u8>>(128);
        thread::Builder::new().spawn(move || {
            while let Ok(bytes) = receive.recv() {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        })?;
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(io::Error::other)?;
        let mut console = Self {
            child,
            #[cfg(windows)]
            job: None,
            master: pair.master,
            output,
            input,
            parser: vt100::Parser::new_with_callbacks(
                nonzero(size.rows),
                nonzero(size.cols),
                SCROLLBACK_ROWS,
                Replies::default(),
            ),
            exit: None,
        };
        #[cfg(windows)]
        {
            console.job = Some(job::Job::attach(console.child.as_ref())?);
        }
        // Answer an initial cursor-position query before waiting for more output.
        console.drain();
        Ok(console)
    }

    /// Drains a bounded amount of output and detects when the process has exited.
    pub(crate) fn drain(&mut self) -> bool {
        let mut changed = false;
        for bytes in self.output.try_iter().take(8) {
            self.parser.process(&bytes);
            changed = true;
        }
        for reply in self.parser.callbacks_mut().0.drain(..) {
            let _ = self.input.try_send(reply);
        }
        if self.exit.is_none() {
            self.exit = match self.child.try_wait() {
                Ok(status) => status.map(|status| status.to_string()),
                Err(error) => Some(error.to_string()),
            };
            changed |= self.exit.is_some();
        }
        changed
    }

    pub(crate) fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    /// Stops the process without closing the terminal or discarding its output.
    ///
    /// On Windows the job also stops descendants, including those of a launcher
    /// that has already exited.
    ///
    /// # Errors
    ///
    /// Returns an error if the child cannot be queried or terminated.
    pub(crate) fn stop(&mut self) -> io::Result<bool> {
        let child_running = self.child.try_wait()?.is_none();
        #[cfg(windows)]
        if let Some(job) = self.job.take() {
            drop(job);
            return Ok(child_running);
        }
        if child_running {
            self.child.kill()?;
        }
        Ok(child_running)
    }

    /// Resizes both the emulator grid and the child PTY to the actual panel.
    pub(crate) fn resize(&mut self, rows: u16, cols: u16) {
        if rows > 0
            && cols > 0
            && self.screen().size() != (nonzero(rows), nonzero(cols))
            && self
                .master
                .resize(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                })
                .is_ok()
        {
            self.parser.set_size(nonzero(rows), nonzero(cols));
        }
    }

    pub(crate) fn scroll(&mut self, rows: isize) {
        let screen = self.parser.screen_mut();
        screen.set_scrollback(screen.scrollback().saturating_add_signed(rows));
    }

    /// Scrolls to a row counted from the oldest retained output.
    pub(crate) fn scroll_to(&mut self, row: usize) {
        let screen = self.parser.screen_mut();
        screen.set_scrollback(screen.scrollback_len().saturating_sub(row));
    }

    /// Encodes a key for the child, using its current cursor-key mode.
    ///
    /// # Errors
    ///
    /// Returns an error if the input queue is full or has disconnected.
    pub(crate) fn key(&mut self, key: KeyEvent) -> io::Result<()> {
        self.send(key_bytes(key, self.screen().application_cursor()))
    }

    /// Sends a mouse event using the protocol requested by the child process.
    ///
    /// Coordinates are one-based cells local to the PTY. Returns `false` when
    /// the child has not enabled mouse input.
    ///
    /// # Errors
    ///
    /// Returns an error if the input queue is full or has disconnected.
    pub(crate) fn mouse(&mut self, event: MouseEvent, column: u16, row: u16) -> io::Result<bool> {
        let screen = self.screen();
        let mode = screen.mouse_protocol_mode();
        if !reports_mouse_event(mode, event.kind) {
            return Ok(false);
        }
        if let Some(bytes) = mouse_bytes(event, column, row, mode, screen.mouse_protocol_encoding())
        {
            self.send(bytes)?;
        }
        Ok(true)
    }

    /// Pastes text using bracketed paste when the child has requested it.
    ///
    /// # Errors
    ///
    /// Returns an error if the input queue is full or has disconnected.
    pub(crate) fn paste(&mut self, text: &str) -> io::Result<()> {
        let text = text.replace('\x1b', "");
        let bytes = if self.screen().bracketed_paste() {
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
        };
        self.send(bytes)
    }

    fn send(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        if !bytes.is_empty() && self.exit.is_none() {
            self.input.try_send(bytes).map_err(io::Error::other)?;
            self.parser.screen_mut().set_scrollback(0);
        }
        Ok(())
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        // Disconnect the bounded output queue before closing ConPTY so its
        // reader can drain the pipe even if the panel was hidden or busy.
        let (_, disconnected) = mpsc::sync_channel(0);
        self.output = disconnected;
        #[cfg(windows)]
        drop(self.job.take());
        if matches!(self.child.try_wait(), Ok(None)) && self.child.kill().is_ok() {
            let _ = self.child.wait();
        }
    }
}

fn nonzero(cells: u16) -> NonZeroU16 {
    NonZeroU16::new(cells).unwrap_or(NonZeroU16::MIN)
}

/// Gives Windows shells a conventional working directory when it fits MAX_PATH.
///
/// The extended form is retained for long paths, non-Unicode names, and
/// device paths. The shorter form avoids a verbose PowerShell provider prompt.
#[cfg(windows)]
fn shell_directory(directory: &Path) -> std::borrow::Cow<'_, Path> {
    use std::{
        borrow::Cow,
        path::{Component, PathBuf, Prefix},
    };

    let Some(Component::Prefix(prefix)) = directory.components().next() else {
        return Cow::Borrowed(directory);
    };
    let Some(text) = directory.to_str() else {
        return Cow::Borrowed(directory);
    };
    let normal = match prefix.kind() {
        Prefix::VerbatimDisk(_) => text.strip_prefix(r"\\?\").map(PathBuf::from),
        Prefix::VerbatimUNC(..) => text
            .strip_prefix(r"\\?\UNC\")
            .map(|tail| PathBuf::from(format!(r"\\{tail}"))),
        _ => None,
    };
    use std::os::windows::ffi::OsStrExt;
    match normal {
        Some(path) if path.as_os_str().encode_wide().count() < 260 => Cow::Owned(path),
        _ => Cow::Borrowed(directory),
    }
}

fn shell() -> CommandBuilder {
    #[cfg(windows)]
    {
        let mut command = CommandBuilder::new("powershell.exe");
        command.args(["-NoLogo", "-NoProfile"]);
        command
    }
    #[cfg(not(windows))]
    CommandBuilder::new_default_prog()
}

/// Answers status/device queries, including the initial ConPTY cursor request.
#[derive(Default)]
struct Replies(Vec<Vec<u8>>);

impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first: Option<u8>,
        second: Option<u8>,
        params: &[&[u16]],
        action: char,
    ) {
        let value = params
            .first()
            .and_then(|values| values.first())
            .copied()
            .unwrap_or(0);
        if first.is_none() && second.is_none() {
            let reply = match (action, value) {
                ('n', 6) => {
                    let (row, col) = screen.cursor_position();
                    format!("\x1b[{};{}R", row + 1, col + 1)
                }
                ('n', 5) => String::from("\x1b[0n"),
                ('c', 0) => String::from("\x1b[?1;2c"),
                _ => return,
            };
            self.0.push(reply.into_bytes());
        }
    }
}

/// Maps Crossterm events to UTF-8 text or the corresponding VT key sequence.
fn key_bytes(key: KeyEvent, application_cursor: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    if key.modifiers.contains(KeyModifiers::ALT) {
        bytes.push(0x1b);
    }
    let sequence = match key.code {
        KeyCode::Char(character) => {
            if key.modifiers.contains(KeyModifiers::CONTROL)
                && let Some(control) = control_byte(character)
            {
                bytes.push(control);
            } else {
                bytes.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
            }
            return bytes;
        }
        KeyCode::Up if application_cursor => "\x1bOA",
        KeyCode::Down if application_cursor => "\x1bOB",
        KeyCode::Right if application_cursor => "\x1bOC",
        KeyCode::Left if application_cursor => "\x1bOD",
        KeyCode::Up => "\x1b[A",
        KeyCode::Down => "\x1b[B",
        KeyCode::Right => "\x1b[C",
        KeyCode::Left => "\x1b[D",
        KeyCode::Home => "\x1b[H",
        KeyCode::End => "\x1b[F",
        KeyCode::PageUp => "\x1b[5~",
        KeyCode::PageDown => "\x1b[6~",
        KeyCode::Insert => "\x1b[2~",
        KeyCode::Delete => "\x1b[3~",
        KeyCode::Backspace => "\x7f",
        KeyCode::Enter => "\r",
        KeyCode::Tab => "\t",
        KeyCode::BackTab => "\x1b[Z",
        KeyCode::Esc => "\x1b",
        KeyCode::F(number @ 1..=12) => {
            const FUNCTION_KEYS: [&str; 12] = [
                "\x1bOP", "\x1bOQ", "\x1bOR", "\x1bOS", "\x1b[15~", "\x1b[17~", "\x1b[18~",
                "\x1b[19~", "\x1b[20~", "\x1b[21~", "\x1b[23~", "\x1b[24~",
            ];
            FUNCTION_KEYS[usize::from(number - 1)]
        }
        _ => return Vec::new(),
    };
    bytes.extend_from_slice(sequence.as_bytes());
    bytes
}

fn control_byte(character: char) -> Option<u8> {
    match character.to_ascii_uppercase() {
        character @ '@'..='_' => Some(character as u8 & 0x1f),
        ' ' => Some(0),
        '?' => Some(0x7f),
        _ => None,
    }
}

fn mouse_bytes(
    event: MouseEvent,
    column: u16,
    row: u16,
    mode: MouseProtocolMode,
    encoding: MouseProtocolEncoding,
) -> Option<Vec<u8>> {
    let mut button = match event.kind {
        MouseEventKind::Down(button) | MouseEventKind::Up(button) => mouse_button(button),
        MouseEventKind::Drag(button) => {
            if !matches!(
                mode,
                MouseProtocolMode::ButtonMotion | MouseProtocolMode::AnyMotion
            ) {
                return None;
            }
            mouse_button(button) | 32
        }
        MouseEventKind::Moved => {
            if mode != MouseProtocolMode::AnyMotion {
                return None;
            }
            35
        }
        MouseEventKind::ScrollUp => 64,
        MouseEventKind::ScrollDown => 65,
        MouseEventKind::ScrollLeft => 66,
        MouseEventKind::ScrollRight => 67,
    };
    let release = matches!(event.kind, MouseEventKind::Up(_));
    if release && mode == MouseProtocolMode::Press {
        return None;
    }
    button += mouse_modifiers(event);
    if matches!(event.kind, MouseEventKind::Up(_)) {
        button = match encoding {
            MouseProtocolEncoding::Sgr => button,
            MouseProtocolEncoding::Default | MouseProtocolEncoding::Utf8 => {
                3 + mouse_modifiers(event)
            }
        };
    }

    match encoding {
        MouseProtocolEncoding::Sgr => Some(
            format!(
                "\x1b[<{button};{column};{row}{}",
                if release { 'm' } else { 'M' }
            )
            .into_bytes(),
        ),
        MouseProtocolEncoding::Default => {
            let [button, column, row] = [
                u8::try_from(button + 32).ok()?,
                u8::try_from(column + 32).ok()?,
                u8::try_from(row + 32).ok()?,
            ];
            Some(vec![0x1b, b'[', b'M', button, column, row])
        }
        MouseProtocolEncoding::Utf8 => {
            let mut bytes = vec![0x1b, b'[', b'M'];
            for value in [button, column, row] {
                bytes.extend_from_slice(
                    char::from_u32(u32::from(value) + 32)?
                        .encode_utf8(&mut [0; 4])
                        .as_bytes(),
                );
            }
            Some(bytes)
        }
    }
}

fn reports_mouse_event(mode: MouseProtocolMode, event: MouseEventKind) -> bool {
    match event {
        MouseEventKind::Moved => mode == MouseProtocolMode::AnyMotion,
        MouseEventKind::Drag(_) => {
            matches!(
                mode,
                MouseProtocolMode::ButtonMotion | MouseProtocolMode::AnyMotion
            )
        }
        MouseEventKind::Up(_) => mode != MouseProtocolMode::None,
        MouseEventKind::Down(_)
        | MouseEventKind::ScrollUp
        | MouseEventKind::ScrollDown
        | MouseEventKind::ScrollLeft
        | MouseEventKind::ScrollRight => mode != MouseProtocolMode::None,
    }
}

fn mouse_button(button: MouseButton) -> u16 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    }
}

fn mouse_modifiers(event: MouseEvent) -> u16 {
    let modifiers = event.modifiers;
    u16::from(modifiers.contains(KeyModifiers::SHIFT)) * 4
        + u16::from(modifiers.contains(KeyModifiers::ALT)) * 8
        + u16::from(modifiers.contains(KeyModifiers::CONTROL)) * 16
}

#[cfg(test)]
#[path = "../../tests/unit/terminal/console.rs"]
mod tests;
