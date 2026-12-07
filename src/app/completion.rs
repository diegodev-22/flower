//! Coordinates completion requests and guards against stale editor edits.
//!
//! Local templates can be offered before the language server answers.
//! The workbench keeps at most one server request in flight and retains the
//! latest waiting request rather than replaying every intermediate keystroke.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::{
    editor::snippets::{self, Snippet},
    i18n::Message,
    lsp::{self, Client, Failure, Language, Project, Request, completion::Suggestion},
};

use super::{App, EditorSide, Focus, Overlay};

const COMPLETION_IDLE: Duration = Duration::from_millis(180);

/// Identifies the source view and exact buffer position for a completion.
///
/// `caret` is a document byte offset. Matching the revision alone is
/// insufficient because the user can move the caret without editing.
#[derive(Clone, PartialEq, Eq)]
struct Anchor {
    path: PathBuf,
    revision: usize,
    caret: usize,
    side: EditorSide,
}

struct Query {
    anchor: Anchor,
    manual: bool,
}

/// An item in the same completion popup, regardless of its source.
pub(crate) enum Choice {
    Snippet(Snippet, bool),
    Server(Suggestion),
}

impl Choice {
    pub(crate) fn label(&self) -> &str {
        match self {
            Self::Snippet(snippet, javascript) => snippet.label(*javascript),
            Self::Server(suggestion) => &suggestion.label,
        }
    }
}

#[derive(Default)]
pub(super) struct Completion {
    client: Option<Client>,
    failed_project: Option<Project>,
    waiting: bool,
    target: Option<Query>,
    queued: Option<Query>,
    automatic_at: Option<Instant>,
    visible: Option<Query>,
    items: Vec<Choice>,
    selected: usize,
}

impl App {
    fn completion_anchor(&self) -> Option<Anchor> {
        if self.focus != Focus::Editor
            || self.git.comparison.is_some()
            || !matches!(self.overlay, Overlay::None)
            || self.editor_is_preview(self.editor_side)
        {
            return None;
        }
        let tab = self.active_text()?;
        let buffer = &tab.document.buffer;
        buffer.selection().is_none().then(|| Anchor {
            path: tab.document.path.clone(),
            revision: buffer.revision(),
            caret: buffer.cursor_byte(),
            side: self.editor_side,
        })
    }

    pub(super) fn dismiss_completion(&mut self) {
        let completion = &mut self.completion;
        let manual = completion.target.take().is_some_and(|query| query.manual)
            || completion.queued.as_ref().is_some_and(|query| query.manual);
        if manual && completion.waiting {
            self.status = None;
        }
        completion.queued = None;
        completion.automatic_at = None;
        completion.visible = None;
        completion.items.clear();
        completion.selected = 0;
    }

    /// Requests suggestions for the active source view when eligible.
    ///
    /// Manual requests can report why completion is unavailable and retry a
    /// failed server startup; automatic requests avoid repeated failure notices.
    pub(super) fn request_completion(&mut self, manual: bool) {
        self.completion.automatic_at = None;
        let Some(anchor) = self.completion_anchor() else {
            return;
        };
        let Some(language) = Language::for_path(&anchor.path) else {
            if manual {
                self.set_status(Some(Message::new("completion-unsupported")));
            }
            return;
        };
        if manual {
            self.show_snippets(&anchor, language, true);
        }
        let Some(project) = Project::for_file(&anchor.path, language) else {
            if manual && self.completion.items.is_empty() {
                self.set_status(Some(Message::new("completion-needs-cargo")));
            }
            return;
        };
        let Some(tab) = self.active_text() else {
            return;
        };
        if tab.document.buffer.as_str().len() > lsp::MAX_DOCUMENT_BYTES {
            if manual {
                self.set_status(Some(Message::new("completion-file-too-large")));
            }
            return;
        }
        if self
            .completion
            .client
            .as_ref()
            .is_none_or(|client| client.project != project)
        {
            if !manual && self.completion.failed_project.as_ref() == Some(&project) {
                return;
            }
            self.completion.client = None;
            self.completion.waiting = false;
            self.completion.target = None;
            self.completion.queued = None;
            match Client::start(project.clone()) {
                Ok(client) => self.completion.client = Some(client),
                Err(error) => {
                    self.completion.failed_project = Some(project);
                    if manual {
                        self.set_status(Some(Message::error("completion-error", error)));
                    }
                    return;
                }
            }
        }
        if manual && self.completion.items.is_empty() {
            self.set_status(Some(Message::new("completion-waiting")));
        }
        let query = Query { anchor, manual };
        if self.completion.waiting {
            match &mut self.completion.target {
                Some(pending) if pending.anchor == query.anchor => pending.manual |= manual,
                _ => self.completion.queued = Some(query),
            }
        } else {
            self.submit_completion(query);
        }
    }

    fn submit_completion(&mut self, query: Query) {
        let Some(client) = &self.completion.client else {
            return;
        };
        let Some(tab) = self.active_text() else {
            return;
        };
        let buffer = &tab.document.buffer;
        let Some(language) = Language::for_path(&query.anchor.path) else {
            return;
        };
        let row = buffer.position().0;
        let Some((start, _)) = buffer.lines_from(row).next() else {
            return;
        };
        let text = buffer.as_str();
        let request = Request {
            path: query.anchor.path.clone(),
            language,
            position: lsp::completion::position(row, &text[start..query.anchor.caret]),
            text: text.to_owned(),
            caret: query.anchor.caret,
        };
        if client.request(request) {
            self.completion.target = Some(query);
            self.completion.waiting = true;
        } else {
            let server = client.project.server;
            self.completion.failed_project = self
                .completion
                .client
                .take()
                .map(|client| client.project.clone());
            if query.manual {
                self.set_status(Some(missing_server(server)));
            }
        }
    }

    fn show_snippets(&mut self, anchor: &Anchor, language: Language, manual: bool) {
        let javascript = language.server == lsp::Server::TypeScript;
        let items: Vec<_> = self
            .active_text()
            .filter(|_| javascript || language.server == lsp::Server::Rust)
            .map(|tab| {
                snippets::matching(&tab.document.buffer, manual)
                    .map(|snippet| Choice::Snippet(snippet, javascript))
                    .collect()
            })
            .unwrap_or_default();
        self.completion.visible = (!items.is_empty()).then(|| Query {
            anchor: anchor.clone(),
            manual,
        });
        self.completion.items = items;
        self.completion.selected = 0;
    }

    /// Shows local templates and debounces semantic requests for supported files.
    pub(super) fn schedule_completion(&mut self) {
        let Some(anchor) = self.completion_anchor() else {
            return;
        };
        let Some(language) = Language::for_path(&anchor.path) else {
            return;
        };
        self.show_snippets(&anchor, language, false);
        if self.completion.items.is_empty()
            && let Some(tab) = self.active_text()
            && tab.document.buffer.as_str().len() <= lsp::MAX_DOCUMENT_BYTES
            && snippets::completion_prefix(
                &tab.document.buffer,
                language.server == lsp::Server::Python,
            )
            .is_some_and(|prefix| prefix.qualified || prefix.range.len() >= 2)
        {
            self.completion.automatic_at = Some(Instant::now() + COMPLETION_IDLE);
        }
    }

    /// Returns the pending auto-completion deadline for the terminal event loop.
    pub(crate) fn completion_deadline(&self) -> Option<Instant> {
        self.completion.automatic_at
    }

    /// Keeps the event loop polling while a completion request is outstanding.
    pub(crate) fn completion_busy(&self) -> bool {
        self.completion.waiting
    }

    /// Reads suggestions without blocking and ignores results for an old caret.
    pub(crate) fn poll_completion(&mut self) -> bool {
        if self
            .completion_deadline()
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.request_completion(false);
        }
        if !self.completion.waiting {
            return false;
        }
        let Some(client) = &self.completion.client else {
            return false;
        };
        let Some(reply) = client.poll() else {
            return false;
        };
        let server = client.project.server;
        self.completion.waiting = false;
        let current = self.completion_anchor();
        let target = self
            .completion
            .target
            .take()
            .filter(|target| Some(&target.anchor) == current.as_ref());
        let queued = self
            .completion
            .queued
            .take()
            .filter(|queued| Some(&queued.anchor) == current.as_ref());
        let connection_failed = matches!(reply, Err(Failure::Missing | Failure::Connection(_)));
        if connection_failed {
            self.completion.failed_project = self
                .completion
                .client
                .take()
                .map(|client| client.project.clone());
        } else if let Some(queued) = queued {
            let manual = queued.manual;
            self.submit_completion(queued);
            return manual;
        }
        let Some(target) = target.or(queued) else {
            return false;
        };
        let notice = match reply {
            Ok(items) if items.is_empty() && self.completion.items.is_empty() => {
                Some(Message::new("completion-empty"))
            }
            Ok(items) => {
                self.completion
                    .items
                    .extend(items.into_iter().map(Choice::Server));
                if target.manual {
                    self.status = None;
                }
                self.completion.visible = Some(target);
                return true;
            }
            Err(Failure::Missing) => Some(missing_server(server)),
            Err(Failure::Request(error)) => Some(Message::error("completion-error", error)),
            Err(Failure::Connection(error)) => Some(
                Message::error("completion-connection-error", error).with("server", server.name()),
            ),
        };
        if target.manual {
            self.set_status(notice);
        }
        target.manual
    }

    /// Returns the visible choices only if their document and caret still match.
    pub(crate) fn completion_choices(&self) -> Option<(&[Choice], usize)> {
        let completion = &self.completion;
        (!completion.items.is_empty()
            && completion
                .visible
                .as_ref()
                .is_some_and(|query| self.completion_anchor().as_ref() == Some(&query.anchor)))
        .then_some((&completion.items, completion.selected))
    }

    pub(super) fn completion_key(&mut self, key: KeyEvent) -> bool {
        let invoke = matches!(key.code, KeyCode::Char(' ' | '@'))
            && key.modifiers == KeyModifiers::CONTROL
            || matches!(key.code, KeyCode::F(4) | KeyCode::Null) && key.modifiers.is_empty();
        if self.focus == Focus::Editor && matches!(self.overlay, Overlay::None) && invoke {
            self.request_completion(true);
            return true;
        }
        if self.completion_choices().is_some() && key.modifiers.is_empty() {
            let completion = &mut self.completion;
            match key.code {
                KeyCode::Up => completion.selected = completion.selected.saturating_sub(1),
                KeyCode::Down => {
                    completion.selected = (completion.selected + 1).min(completion.items.len() - 1);
                }
                KeyCode::Enter
                    if completion
                        .visible
                        .as_ref()
                        .is_some_and(|query| !query.manual) =>
                {
                    self.dismiss_completion();
                    return false;
                }
                KeyCode::Enter | KeyCode::Tab => {
                    let suggestion = completion.items.swap_remove(completion.selected);
                    self.dismiss_completion();
                    let slot = self.editor_view_slot(self.editor_side);
                    if let Some(tab) = self.active_text_mut() {
                        let buffer = &mut tab.document.buffer;
                        let applied = match suggestion {
                            Choice::Snippet(snippet, javascript) => {
                                snippet.apply(buffer, javascript)
                            }
                            Choice::Server(suggestion) => suggestion.apply(buffer),
                        };
                        if applied {
                            tab.views[slot].reveal_cursor = true;
                        }
                    }
                }
                KeyCode::Esc => self.dismiss_completion(),
                _ => {
                    self.dismiss_completion();
                    return false;
                }
            }
            return true;
        }
        if key.code == KeyCode::Esc && self.completion.waiting && self.completion.target.is_some() {
            self.dismiss_completion();
            return true;
        }
        self.dismiss_completion();
        false
    }
}

fn missing_server(server: lsp::Server) -> Message {
    Message::new("completion-unavailable").with("server", server.name())
}
