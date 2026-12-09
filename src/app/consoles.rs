//! Manages the integrated terminal panel, its sessions, and split groups.
//!
//! Selecting a session changes the displayed group and input destination.
//! Hidden sessions still drain output so their shells can continue running
//! while the workbench displays another pane.

use portable_pty::CommandBuilder;
use tempfile::TempDir;

use crate::{
    i18n::{Language, Message},
    terminal::console::Console,
};

use super::{App, Focus, Overlay};

/// A terminal menu or session-list action.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConsoleAction {
    New,
    Split,
    Toggle,
    CloseAll,
    Select(usize),
    Close(usize),
}

impl ConsoleAction {
    /// Returns the localized action's message identifier.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::New => "terminal-new",
            Self::Split => "terminal-split",
            Self::Toggle => "terminal-toggle",
            Self::CloseAll => "terminal-close-all",
            Self::Select(_) => "terminal-title",
            Self::Close(_) => "terminal-close",
        }
    }
}

/// An integrated terminal and the identity it keeps until closed.
pub(crate) struct Session {
    pub(crate) number: usize,
    group: usize,
    pub(crate) console: Console,
    // Shut down the process before dropping any build products it may be using.
    kind: SessionKind,
}

/// Keeps temporary build products alive for the lifetime of a run session.
enum SessionKind {
    Shell,
    Github,
    Run { _artifacts: Option<TempDir> },
}

impl Session {
    pub(crate) fn name(&self, language: Language) -> std::borrow::Cow<'static, str> {
        match self.kind {
            SessionKind::Run { .. } => language.text("run-menu"),
            SessionKind::Github => "GitHub".into(),
            SessionKind::Shell if cfg!(windows) => "PowerShell".into(),
            SessionKind::Shell => "Shell".into(),
        }
    }
}

/// Stores terminals across panel hide and show, grouped into single or split views.
#[derive(Default)]
pub(crate) struct Consoles {
    pub(crate) visible: bool,
    pub(crate) height: Option<u16>,
    /// Requested width of the left grid when two sessions share a group.
    pub(crate) split_width: Option<u16>,
    pub(crate) sessions: Vec<Session>,
    pub(crate) active: usize,
    pub(crate) list_top: usize,
    next: usize,
}

impl Consoles {
    /// Returns the session that currently receives terminal input.
    pub(crate) fn active_mut(&mut self) -> Option<&mut Console> {
        self.sessions
            .get_mut(self.active)
            .map(|session| &mut session.console)
    }

    /// Returns the indices rendered side by side in the selected group.
    pub(crate) fn visible_sessions(&self) -> impl Iterator<Item = usize> + '_ {
        let group = self.sessions.get(self.active).map(|session| session.group);
        self.sessions
            .iter()
            .enumerate()
            .filter_map(move |(index, session)| (Some(session.group) == group).then_some(index))
    }

    /// Reports whether a session shares a side-by-side view with another session.
    pub(crate) fn is_split_session(&self, index: usize) -> bool {
        let Some(session) = self.sessions.get(index) else {
            return false;
        };
        self.sessions
            .iter()
            .filter(|other| other.group == session.group)
            .take(2)
            .count()
            > 1
    }

    /// Scrolls the right-hand list without changing the selected session.
    pub(crate) fn scroll_list(&mut self, delta: isize, height: u16) {
        self.list_top = self
            .list_top
            .saturating_add_signed(delta)
            .min(self.sessions.len().saturating_sub(usize::from(height)));
    }

    /// Reads all sessions, including hidden ones, and reports visible changes.
    pub(crate) fn drain(&mut self) -> bool {
        let mut changed = false;
        for session in &mut self.sessions {
            changed |= session.console.drain();
        }
        changed && self.visible
    }
}

impl App {
    /// Returns the index of the dedicated execution session, if still open.
    pub(super) fn run_console_index(&self) -> Option<usize> {
        self.consoles
            .sessions
            .iter()
            .position(|session| matches!(session.kind, SessionKind::Run { .. }))
    }

    /// Replaces the execution session after a new console starts successfully.
    ///
    /// # Errors
    ///
    /// Returns an error if the console cannot start. The old session is kept.
    pub(super) fn launch_run_console(
        &mut self,
        cwd: &std::path::Path,
        command: CommandBuilder,
        artifacts: Option<TempDir>,
    ) -> std::io::Result<()> {
        let console = Console::spawn_command(cwd, command)?;
        if let Some(index) = self.run_console_index() {
            self.console_action(ConsoleAction::Close(index));
        }
        self.add_console(
            console,
            SessionKind::Run {
                _artifacts: artifacts,
            },
            None,
        );
        Ok(())
    }

    /// Launches a shell or a supplied program in the current workspace directory.
    ///
    /// A split joins the active group if it has room. With no active group,
    /// or when `split` is `false`, the session starts in its own group.
    /// Reports a full group or startup failure in the status bar.
    pub(super) fn launch_console(&mut self, split: bool, command: Option<(&str, &[&str])>) {
        let consoles = &self.consoles;
        let group = consoles
            .sessions
            .get(consoles.active)
            .map(|session| session.group);
        if split && consoles.visible_sessions().count() >= 2 {
            self.consoles.visible = true;
            self.focus = Focus::Terminal;
            self.set_status(Some(Message::new("terminal-split-limit")));
            return;
        }
        let result = Console::spawn(self.workspace_directory(), command);
        match result {
            Ok(console) => {
                let kind = if command.is_some() {
                    SessionKind::Github
                } else {
                    SessionKind::Shell
                };
                self.add_console(console, kind, group.filter(|_| split));
            }
            Err(error) => self.set_status(Some(Message::error("terminal-error", error))),
        }
    }

    fn add_console(&mut self, console: Console, kind: SessionKind, group: Option<usize>) {
        let consoles = &mut self.consoles;
        consoles.next += 1;
        consoles.sessions.push(Session {
            number: consoles.next,
            kind,
            group: group.unwrap_or(consoles.next),
            console,
        });
        consoles.active = consoles.sessions.len() - 1;
        consoles.list_top = consoles.active;
        consoles.visible = true;
        self.focus = Focus::Terminal;
        self.status = None;
    }

    /// Keeps hidden sessions running, but drops processes when they are closed.
    pub(super) fn console_action(&mut self, action: ConsoleAction) {
        self.overlay = Overlay::None;
        match action {
            ConsoleAction::New => self.launch_console(false, None),
            ConsoleAction::Split => self.launch_console(!self.consoles.sessions.is_empty(), None),
            ConsoleAction::Toggle if self.consoles.sessions.is_empty() => {
                self.launch_console(false, None)
            }
            ConsoleAction::Toggle => {
                self.consoles.visible = !self.consoles.visible;
                self.focus = if self.consoles.visible {
                    Focus::Terminal
                } else {
                    Focus::Editor
                };
            }
            ConsoleAction::Select(index) if index < self.consoles.sessions.len() => {
                self.consoles.active = index;
                self.focus = Focus::Terminal;
            }
            ConsoleAction::Close(index) if index < self.consoles.sessions.len() => {
                let consoles = &mut self.consoles;
                let group = consoles.sessions[index].group;
                consoles.sessions.remove(index);
                if index == consoles.active {
                    consoles.active = consoles
                        .sessions
                        .iter()
                        .position(|session| session.group == group)
                        .unwrap_or_else(|| index.min(consoles.sessions.len().saturating_sub(1)));
                } else if index < consoles.active {
                    consoles.active -= 1;
                }
            }
            ConsoleAction::CloseAll => self.consoles.sessions.clear(),
            _ => {}
        }
        if self.consoles.sessions.is_empty() {
            self.consoles.active = 0;
            self.consoles.list_top = 0;
            self.consoles.split_width = None;
            self.consoles.visible = false;
            if self.focus == Focus::Terminal {
                self.focus = Focus::Editor;
            }
        }
    }
}
