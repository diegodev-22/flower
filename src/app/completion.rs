//! Coordinates Rust completion requests and guards against stale editor edits.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::{
    i18n::Message,
    lsp::{self, Client, Failure, Request, completion::Suggestion},
};

use super::{App, EditorSide, Focus, Overlay};

#[derive(Clone, PartialEq, Eq)]
struct Anchor {
    path: PathBuf,
    revision: usize,
    caret: usize,
    side: EditorSide,
}

#[derive(Default)]
pub(super) struct Completion {
    client: Option<Client>,
    waiting: bool,
    target: Option<Anchor>,
    queued: Option<Anchor>,
    items: Vec<Suggestion>,
    selected: usize,
}

impl App {
    fn completion_anchor(&self) -> Option<Anchor> {
        if self.focus != Focus::Editor
            || !matches!(self.overlay, Overlay::None)
            || self.editor_is_preview(self.editor_side)
        {
            return None;
        }
        let tab = self.active_tab()?;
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
        if completion.target.take().is_some() && completion.waiting {
            self.status = None;
        }
        completion.queued = None;
        completion.items.clear();
        completion.selected = 0;
    }

    fn request_completion(&mut self) {
        let Some(anchor) = self.completion_anchor() else {
            return;
        };
        let Some(root) = lsp::cargo_root(&anchor.path).map(ToOwned::to_owned) else {
            self.status = Some(Message::new("completion-needs-cargo"));
            return;
        };
        let Some(tab) = self.active_tab() else {
            return;
        };
        if tab.document.buffer.as_str().len() > lsp::MAX_DOCUMENT_BYTES {
            self.status = Some(Message::new("completion-file-too-large"));
            return;
        }
        if self
            .completion
            .client
            .as_ref()
            .is_none_or(|client| client.root != root)
        {
            self.completion = Completion::default();
            match Client::start(root) {
                Ok(client) => self.completion.client = Some(client),
                Err(error) => {
                    self.status = Some(Message::error("completion-error", error));
                    return;
                }
            }
        }
        self.completion.items.clear();
        self.completion.selected = 0;
        self.status = Some(Message::new("completion-waiting"));
        if self.completion.waiting {
            if self.completion.target.as_ref() != Some(&anchor) {
                self.completion.queued = Some(anchor);
            }
        } else {
            self.submit_completion(anchor);
        }
    }

    fn submit_completion(&mut self, anchor: Anchor) {
        let Some(client) = &self.completion.client else {
            return;
        };
        let Some(tab) = self.active_tab() else {
            return;
        };
        let buffer = &tab.document.buffer;
        let row = buffer.position().0;
        let Some((start, _)) = buffer.lines_from(row).next() else {
            return;
        };
        let text = buffer.as_str();
        let request = Request {
            path: anchor.path.clone(),
            position: lsp::completion::position(row, &text[start..anchor.caret]),
            text: text.to_owned(),
            caret: anchor.caret,
        };
        if client.request(request) {
            self.completion.target = Some(anchor);
            self.completion.waiting = true;
        } else {
            self.completion = Completion::default();
            self.status = Some(Message::new("completion-unavailable"));
        }
    }

    /// Keeps the event loop polling while a completion request is outstanding.
    pub(crate) fn completion_busy(&self) -> bool {
        self.completion.waiting
    }

    /// Reads suggestions without blocking and ignores results for an old caret.
    pub(crate) fn poll_completion(&mut self) -> bool {
        if !self.completion.waiting {
            return false;
        }
        let Some(reply) = self.completion.client.as_ref().and_then(Client::poll) else {
            return false;
        };
        self.completion.waiting = false;
        let current = self.completion_anchor();
        let target = self.completion.target.take();
        let queued = self
            .completion
            .queued
            .take()
            .filter(|queued| Some(queued) == current.as_ref());
        let connection_failed = matches!(reply, Err(Failure::Missing | Failure::Connection(_)));
        if connection_failed {
            self.completion.client = None;
        } else if let Some(queued) = queued.as_ref() {
            self.submit_completion(queued.clone());
            return true;
        }
        if current.is_none() || (current != target && queued.is_none()) {
            return false;
        }
        self.status = match reply {
            Ok(items) if items.is_empty() => Some(Message::new("completion-empty")),
            Ok(items) => {
                self.completion.items = items;
                self.completion.selected = 0;
                self.completion.target = target;
                None
            }
            Err(Failure::Missing) => Some(Message::new("completion-unavailable")),
            Err(Failure::Request(error)) => Some(Message::error("completion-error", error)),
            Err(Failure::Connection(error)) => {
                Some(Message::error("completion-connection-error", error))
            }
        };
        true
    }

    /// Returns the visible choices only if their document and caret still match.
    pub(crate) fn completion_choices(&self) -> Option<(&[Suggestion], usize)> {
        let completion = &self.completion;
        (!completion.items.is_empty() && completion.target == self.completion_anchor())
            .then_some((&completion.items, completion.selected))
    }

    pub(super) fn completion_key(&mut self, key: KeyEvent) -> bool {
        if self.focus == Focus::Editor
            && matches!(self.overlay, Overlay::None)
            && matches!(key.code, KeyCode::Char(' ' | '@') | KeyCode::Null)
            && (key.modifiers == KeyModifiers::CONTROL || key.code == KeyCode::Null)
        {
            self.request_completion();
            return true;
        }
        if self.completion_choices().is_some() && key.modifiers.is_empty() {
            let completion = &mut self.completion;
            match key.code {
                KeyCode::Up => completion.selected = completion.selected.saturating_sub(1),
                KeyCode::Down => {
                    completion.selected = (completion.selected + 1).min(completion.items.len() - 1);
                }
                KeyCode::Enter | KeyCode::Tab => {
                    let suggestion = completion.items.swap_remove(completion.selected);
                    self.dismiss_completion();
                    let slot = self.editor_view_slot(self.editor_side);
                    if let Some(tab) = self.active_tab_mut()
                        && suggestion.apply(&mut tab.document.buffer)
                    {
                        tab.views[slot].reveal_cursor = true;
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
