//! Runs a modal search against the active text buffer, including unsaved edits.
//!
//! Small buffers are indexed immediately. Larger requests are debounced and
//! indexed off the event loop, with at most one job per dialog and cancellation
//! when the query changes or the view closes.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use crate::{
    editor::{search::MatchIndex, text::TextBuffer},
    i18n::Message,
};

use super::{App, Focus, Overlay};

const INLINE_BYTES: usize = 64 * 1024;
const MAX_QUERY_BYTES: usize = 4096;
const SEARCH_DELAY: Duration = Duration::from_millis(45);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FindAction {
    Previous,
    Next,
    MatchCase,
    WholeWord,
    Close,
}

pub(crate) struct DocumentFind {
    pub(crate) input: TextBuffer,
    pub(crate) left: usize,
    pub(crate) match_case: bool,
    pub(crate) whole_word: bool,
    pub(crate) current: Option<usize>,
    pub(crate) error: Option<Message>,
    origin: usize,
    matches: Option<MatchIndex>,
    next: Option<Instant>,
    job: Option<FindJob>,
}

struct FindJob {
    canceled: Arc<AtomicBool>,
    receiver: Receiver<Result<MatchIndex, regex::Error>>,
}

impl Drop for FindJob {
    fn drop(&mut self) {
        self.canceled.store(true, Ordering::Relaxed);
    }
}

impl DocumentFind {
    fn new(query: String, origin: usize) -> Self {
        let mut input = TextBuffer::new(query);
        input.select_all();
        Self {
            input,
            origin,
            left: 0,
            match_case: false,
            whole_word: false,
            current: None,
            error: None,
            matches: None,
            next: None,
            job: None,
        }
    }

    pub(crate) fn count(&self) -> usize {
        self.matches.as_ref().map_or(0, |matches| matches.count)
    }

    pub(crate) fn pending(&self) -> bool {
        self.next.is_some()
            || self
                .job
                .as_ref()
                .is_some_and(|job| !job.canceled.load(Ordering::Relaxed))
    }

    fn request(&mut self, buffer: &mut TextBuffer, now: Instant) {
        if self.current.take().is_some() {
            buffer.clear_selection();
        }
        if let Some(job) = &self.job {
            job.canceled.store(true, Ordering::Relaxed);
        }
        self.next = None;
        self.matches = None;
        self.error = None;
        let query = self.input.as_str();
        if query.is_empty() {
            return;
        }
        if query.len() > MAX_QUERY_BYTES {
            self.error = Some(Message::new("find-query-too-long"));
        } else if buffer.as_str().len() <= INLINE_BYTES {
            let result = MatchIndex::build(
                buffer.as_str(),
                query,
                self.match_case,
                self.whole_word,
                &AtomicBool::new(false),
            );
            self.accept(result, buffer);
        } else {
            self.next = Some(now + SEARCH_DELAY);
        }
    }

    fn accept(&mut self, result: Result<MatchIndex, regex::Error>, buffer: &mut TextBuffer) {
        match result {
            Ok(matches) => {
                if let Some((index, range)) = matches.starting_at(buffer.as_str(), self.origin) {
                    buffer.select_bytes(range);
                    self.current = Some(index);
                }
                self.matches = Some(matches);
            }
            Err(error) => self.error = Some(Message::error("search-error", error)),
        }
    }

    fn poll(&mut self, buffer: &mut TextBuffer, now: Instant) -> bool {
        let mut redraw = false;
        if let Some(job) = &self.job {
            let result = job.receiver.try_recv();
            if matches!(result, Err(TryRecvError::Empty)) {
                return false;
            }
            if !job.canceled.load(Ordering::Relaxed) {
                match result {
                    Ok(index) => self.accept(index, buffer),
                    Err(_) => self.error = Some(Message::new("search-worker-closed")),
                }
                redraw = true;
            }
            self.job = None;
        }
        if self.next.is_some_and(|deadline| now >= deadline) {
            self.next = None;
            self.start(buffer.as_str());
            redraw |= self.error.is_some();
        }
        redraw
    }

    fn start(&mut self, text: &str) {
        let text = text.to_owned();
        let query = self.input.as_str().to_owned();
        let (match_case, whole_word) = (self.match_case, self.whole_word);
        let canceled = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&canceled);
        let (send, receiver) = mpsc::channel();
        match thread::Builder::new().spawn(move || {
            let result = MatchIndex::build(&text, &query, match_case, whole_word, &worker_cancel);
            let _ = send.send(result);
        }) {
            Ok(_) => self.job = Some(FindJob { canceled, receiver }),
            Err(error) => self.error = Some(Message::error("search-error", error)),
        }
    }

    fn step(&mut self, buffer: &mut TextBuffer, forward: bool) {
        let (Some(matches), Some(current)) = (&self.matches, self.current) else {
            return;
        };
        let step = if forward { 1 } else { matches.count - 1 };
        let index = (current + step) % matches.count;
        if let Some(range) = matches.occurrence(buffer.as_str(), index) {
            buffer.select_bytes(range);
            self.current = Some(index);
        }
    }
}

impl App {
    pub(super) fn open_document_find(&mut self) {
        if self.git.comparison.is_some() || self.editor_is_preview(self.editor_side) {
            self.set_status(Some(Message::new("find-text-only")));
            return;
        }
        let Some(tab) = self.active_text() else {
            self.set_status(Some(Message::new("find-text-only")));
            return;
        };
        let buffer = &tab.document.buffer;
        let origin = buffer
            .selection()
            .map_or_else(|| buffer.cursor_byte(), |range| range.start);
        let query = buffer
            .selected_text()
            .filter(|text| text.len() <= MAX_QUERY_BYTES && !text.contains(['\r', '\n']))
            .unwrap_or(&self.last_find_query)
            .to_owned();
        self.dismiss_completion();
        self.scroll_drag = None;
        self.selecting_text = false;
        self.focus = Focus::Editor;
        self.overlay = Overlay::Find(Box::new(DocumentFind::new(query, origin)));
        self.request_document_find();
        self.reveal_editor_cursors();
    }

    pub(super) fn request_document_find(&mut self) {
        self.update_document_find(|find, buffer| {
            find.request(buffer, Instant::now());
            true
        });
    }

    /// Discards offsets from the old buffer before searching a reloaded document.
    pub(super) fn reload_document_find(&mut self) {
        self.update_document_find(|find, buffer| {
            find.origin = buffer.cursor_byte();
            find.request(buffer, Instant::now());
            true
        });
    }

    pub(super) fn document_find_action(&mut self, action: FindAction) {
        if action == FindAction::Close {
            self.cancel_overlay();
            return;
        }
        self.update_document_find(|find, buffer| {
            match action {
                FindAction::Previous | FindAction::Next => {
                    find.step(buffer, action == FindAction::Next)
                }
                FindAction::MatchCase | FindAction::WholeWord => {
                    match action {
                        FindAction::MatchCase => find.match_case ^= true,
                        _ => find.whole_word ^= true,
                    }
                    find.request(buffer, Instant::now());
                }
                FindAction::Close => return false,
            }
            true
        });
    }

    pub(crate) fn poll_document_find(&mut self, now: Instant) -> bool {
        self.update_document_find(|find, buffer| find.poll(buffer, now))
    }

    pub(crate) fn document_find_deadline(&self) -> Option<Instant> {
        match &self.overlay {
            Overlay::Find(find) if find.job.is_none() => find.next,
            _ => None,
        }
    }

    pub(crate) fn document_find_busy(&self) -> bool {
        matches!(&self.overlay, Overlay::Find(find) if find.job.is_some())
    }

    pub(super) fn remember_document_find(&mut self) {
        if let Overlay::Find(find) = &self.overlay
            && find.input.as_str().len() <= MAX_QUERY_BYTES
        {
            self.last_find_query = find.input.as_str().to_owned();
        }
    }

    fn update_document_find(
        &mut self,
        update: impl FnOnce(&mut DocumentFind, &mut TextBuffer) -> bool,
    ) -> bool {
        let Some(index) = self.active_tab_index() else {
            return false;
        };
        let slot = self.editor_view_slot(self.editor_side);
        let (Overlay::Find(find), Some(tab)) = (&mut self.overlay, self.tabs[index].text_mut())
        else {
            return false;
        };
        let changed = update(find, &mut tab.document.buffer);
        if changed && find.current.is_some() {
            tab.views[slot].reveal_cursor = true;
        }
        changed
    }
}
