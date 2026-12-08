//! Owns the inline Explorer search, its debounce deadline, and the active
//! worker. New queries cancel older work before accepting new results.

mod engine;

use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use crate::{
    editor::{MAX_FILE_BYTES, text::TextBuffer},
    i18n::Message,
};

use super::{App, Focus, Tab};

const QUERY_DELAY: Duration = Duration::from_millis(120);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SearchMode {
    #[default]
    All,
    Paths,
    Text,
}

impl SearchMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => "search-all",
            Self::Paths => "search-paths",
            Self::Text => "search-text",
        }
    }

    pub(crate) fn short_label(self) -> &'static str {
        match self {
            Self::All => "search-all-short",
            Self::Paths => "search-paths-short",
            Self::Text => "search-text-short",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::All => Self::Paths,
            Self::Paths => Self::Text,
            Self::Text => Self::All,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearchAction {
    Mode,
    MatchCase,
    WholeWord,
    Regex,
    Close,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SearchOptions {
    pub(crate) mode: SearchMode,
    pub(crate) case_sensitive: bool,
    pub(crate) whole_word: bool,
    pub(crate) regex: bool,
}

pub(crate) struct Match {
    pub(crate) path: PathBuf,
    pub(crate) directory: bool,
    pub(crate) text: Option<TextMatch>,
}

pub(crate) struct TextMatch {
    pub(crate) row: usize,
    pub(crate) bytes: Range<usize>,
    pub(crate) preview: String,
}

#[derive(Default)]
pub(crate) struct SearchResults {
    pub(crate) matches: Vec<Match>,
    pub(crate) limited: bool,
}

/// Query input and scroll state persist while the user works in the editor.
pub(crate) struct ProjectSearch {
    pub(crate) open: bool,
    pub(crate) input: TextBuffer,
    pub(crate) left: usize,
    pub(crate) options: SearchOptions,
    pub(crate) results: SearchResults,
    pub(crate) selected: usize,
    pub(crate) top: usize,
    pub(super) reveal_selection: bool,
    pub(crate) error: Option<Message>,
    next: Option<Instant>,
    job: Option<Job>,
}

impl Default for ProjectSearch {
    fn default() -> Self {
        Self {
            open: false,
            input: TextBuffer::new(String::new()),
            left: 0,
            options: SearchOptions::default(),
            results: SearchResults::default(),
            selected: 0,
            top: 0,
            reveal_selection: false,
            error: None,
            next: None,
            job: None,
        }
    }
}

struct Job {
    cancel: Arc<AtomicBool>,
    receiver: Receiver<Result<SearchResults, engine::SearchError>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl ProjectSearch {
    pub(super) fn request(&mut self, now: Instant) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.next =
            (self.open && !self.input.as_str().trim().is_empty()).then_some(now + QUERY_DELAY);
        self.results = SearchResults::default();
        self.error = None;
        self.selected = 0;
        self.top = 0;
        self.reveal_selection = false;
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.job.is_none().then_some(self.next).flatten()
    }

    pub(crate) fn needs_poll(&self) -> bool {
        self.job.is_some()
    }

    pub(crate) fn pending(&self) -> bool {
        self.next.is_some()
            || self
                .job
                .as_ref()
                .is_some_and(|job| !job.cancel.load(Ordering::Relaxed))
    }

    pub(crate) fn prepare_view(&mut self, height: u16) {
        let height = usize::from(height).max(1);
        let last = self.results.matches.len().saturating_sub(height);
        if self.reveal_selection {
            self.top = super::reveal(self.top, self.selected, height);
            self.reveal_selection = false;
        }
        self.top = self.top.min(last);
    }

    pub(super) fn select(&mut self, index: usize) {
        self.selected = index.min(self.results.matches.len().saturating_sub(1));
        self.reveal_selection = true;
    }

    fn start(&mut self, root: &Path, unsaved: HashMap<PathBuf, String>) {
        self.next = None;
        let root = root.to_path_buf();
        let query = self.input.as_str().to_owned();
        let options = self.options;
        let cancel = Arc::new(AtomicBool::new(false));
        let canceled = Arc::clone(&cancel);
        let (send, receiver) = mpsc::channel();
        match thread::Builder::new().spawn(move || {
            let result = engine::search(&root, &query, options, unsaved, &canceled);
            let _ = send.send(result);
        }) {
            Ok(_) => self.job = Some(Job { cancel, receiver }),
            Err(error) => self.error = Some(Message::error("search-error", error)),
        }
    }

    fn poll(&mut self) -> bool {
        let Some(job) = &self.job else { return false };
        let result = job.receiver.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return false;
        }
        if !job.cancel.load(Ordering::Relaxed) {
            match result {
                Ok(Ok(results)) => self.results = results,
                Ok(Err(engine::SearchError::Read(error))) => {
                    self.error = Some(Message::error("search-error", error))
                }
                Ok(Err(engine::SearchError::Pattern)) => {
                    self.error = Some(Message::new("search-regex-error"))
                }
                Err(_) => self.error = Some(Message::new("search-worker-closed")),
            }
        }
        self.job = None;
        true
    }
}

impl App {
    pub(super) fn search_focused(&self) -> bool {
        self.search.open && self.focus == Focus::Explorer
    }

    pub(super) fn open_search(&mut self, mode: SearchMode) {
        if self.explorer.is_none() {
            self.set_status(Some(Message::new("search-no-project")));
            return;
        }
        self.dismiss_completion();
        self.scroll_drag = None;
        self.selecting_text = false;
        self.focus = Focus::Explorer;
        self.search.open = true;
        self.search.options.mode = mode;
        self.search.input.select_all();
        self.search.request(Instant::now());
    }

    pub(super) fn search_action(&mut self, action: SearchAction) {
        self.focus = Focus::Explorer;
        match action {
            SearchAction::Mode => self.search.options.mode = self.search.options.mode.next(),
            SearchAction::MatchCase => self.search.options.case_sensitive ^= true,
            SearchAction::WholeWord => self.search.options.whole_word ^= true,
            SearchAction::Regex => self.search.options.regex ^= true,
            SearchAction::Close => {
                self.search.open = false;
                if self.settings.preferences.hide_explorer {
                    self.focus = Focus::Editor;
                }
            }
        }
        self.search.request(Instant::now());
    }

    /// Advances debounced search and discards results from canceled requests.
    pub(crate) fn poll_project_search(&mut self, now: Instant) -> bool {
        let redraw = self.search.poll();
        if self
            .search
            .deadline()
            .is_some_and(|deadline| deadline <= now)
            && let Some(explorer) = &self.explorer
        {
            let unsaved = if self.search.options.mode == SearchMode::Paths {
                HashMap::new()
            } else {
                self.tabs
                    .iter()
                    .filter_map(Tab::text)
                    .filter(|tab| {
                        tab.document.is_dirty() && tab.document.path.starts_with(&explorer.root)
                    })
                    .map(|tab| {
                        let text = tab.document.buffer.as_str();
                        // An oversized dirty buffer shadows the disk file without copying it.
                        let snapshot = if text.len() <= MAX_FILE_BYTES {
                            text.to_owned()
                        } else {
                            String::new()
                        };
                        (tab.document.path.clone(), snapshot)
                    })
                    .collect()
            };
            self.search.start(&explorer.root, unsaved);
            return true;
        }
        redraw
    }

    /// Selects text hits in the editor and reveals folder hits in the tree.
    pub(super) fn open_search_match(&mut self, index: usize) {
        let Some(explorer) = &self.explorer else {
            return;
        };
        let Some(hit) = self.search.results.matches.get(index) else {
            return;
        };
        let path = explorer.root.join(&hit.path);
        let Ok(canonical) = path.canonicalize() else {
            self.set_status(Some(Message::new("search-result-unavailable")));
            return;
        };
        if canonical != path || !canonical.starts_with(&explorer.root) {
            self.set_status(Some(Message::new("search-result-unavailable")));
            return;
        }
        if hit.directory {
            if let Some(explorer) = &mut self.explorer
                && let Err(error) = explorer.reveal_folder(&canonical)
            {
                self.set_status(Some(Message::error("status-folder-error", error)));
                return;
            }
            self.search_action(SearchAction::Close);
            return;
        }
        let text = hit.text.as_ref().map(|text| (text.row, text.bytes.clone()));
        if let Err(error) = self.open_file(canonical) {
            self.set_status(Some(Message::error("status-file-error", error)));
            return;
        }
        if let Some((row, bytes)) = text {
            let slot = self.editor_view_slot(self.editor_side);
            self.previews[self.editor_side.slot()] = None;
            if let Some(tab) = self.active_text_mut() {
                tab.document.buffer.select_line_bytes(row, bytes);
                tab.views[slot].reveal_cursor = true;
            }
        }
    }

    pub(crate) fn refresh_project_search(&mut self) {
        if self.search.open {
            self.search.request(Instant::now());
        }
    }
}
