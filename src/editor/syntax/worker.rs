//! Prepares the first screen of colors, then the rest of the file, off-thread.
//!
//! At most one document is being parsed. An unprepared focused tab can interrupt
//! work on another file without queuing obsolete requests.
//! Results carry document and revision information so the workbench can
//! reject stale colors after an edit or reload.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
};

use super::{MAX_HIGHLIGHT_BYTES, MAX_LINE_BYTES, SyntaxHighlight};
use crate::editor::text::TextBuffer;

/// Keeps the available palette visible while a new revision is parsed.
#[derive(Default)]
pub(crate) struct SyntaxDocument {
    complete: bool,
    snapshot: Option<Arc<SyntaxHighlight>>,
    pending: Option<u64>,
}

impl SyntaxDocument {
    /// Reports whether the file is still waiting for its first colors.
    pub(crate) fn loading(&self) -> bool {
        !self.complete && self.snapshot.is_none()
    }

    /// Reports whether a logical row can be displayed, including plain text.
    pub(crate) fn covers(&self, row: usize) -> bool {
        self.complete
            || self
                .highlight()
                .is_some_and(|syntax| row < syntax.lines.len())
    }

    /// Returns the most recent palette, when the file has a grammar.
    pub(crate) fn highlight(&self) -> Option<&SyntaxHighlight> {
        self.snapshot.as_deref()
    }

    /// Installs progress only if it still belongs to this buffer and revision.
    ///
    /// A first-screen result leaves the job pending. Only the final result
    /// for the current revision clears the buffer's highlight invalidation.
    pub(crate) fn accept(&mut self, buffer: &mut TextBuffer, result: Completion) -> bool {
        if self.pending != Some(result.id) {
            return false;
        }
        if !matches!(result.progress, Progress::FirstScreen(_)) {
            self.pending = None;
        }
        if buffer.revision() != result.revision {
            return false;
        }
        match result.progress {
            Progress::FirstScreen(snapshot) => self.snapshot = Some(snapshot),
            Progress::Finished(snapshot) => self.publish(buffer, snapshot),
            Progress::Cancelled => return false,
        }
        true
    }

    fn publish(&mut self, buffer: &mut TextBuffer, snapshot: Option<Arc<SyntaxHighlight>>) {
        self.snapshot = snapshot;
        self.complete = true;
        buffer.clear_change();
    }
}

struct Request {
    path: PathBuf,
    text: String,
    oversized: bool,
    previous: Option<Arc<SyntaxHighlight>>,
    changed: usize,
    first_screen_rows: Option<usize>,
    cancelled: Arc<AtomicBool>,
}

enum Progress {
    FirstScreen(Arc<SyntaxHighlight>),
    Finished(Option<Arc<SyntaxHighlight>>),
    Cancelled,
}

/// Progress for one document generation and edit revision.
pub(crate) struct Completion {
    id: u64,
    revision: usize,
    progress: Progress,
}

impl Completion {
    pub(crate) fn belongs_to(&self, document: &SyntaxDocument) -> bool {
        document.pending == Some(self.id)
    }
}

struct Worker {
    requests: Sender<Request>,
    results: Receiver<Progress>,
}

impl Worker {
    fn start() -> Option<Self> {
        let (requests, work) = mpsc::channel::<Request>();
        let (done, results) = mpsc::channel();
        thread::Builder::new()
            .name("flower-syntax".into())
            .spawn(move || {
                for request in work {
                    let snapshot = SyntaxHighlight::prepare(
                        &request.path,
                        &request.text,
                        request.oversized,
                        request.previous.as_deref(),
                        request.changed,
                        |snapshot| {
                            if request.cancelled.load(Ordering::Relaxed) {
                                return false;
                            }
                            if request.first_screen_rows == Some(snapshot.lines.len()) {
                                return done
                                    .send(Progress::FirstScreen(Arc::new(snapshot.clone())))
                                    .is_ok();
                            }
                            true
                        },
                    );
                    let progress = if request.cancelled.load(Ordering::Relaxed) {
                        Progress::Cancelled
                    } else {
                        Progress::Finished(snapshot.map(Arc::new))
                    };
                    if done.send(progress).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { requests, results })
    }
}

struct Pending {
    id: u64,
    revision: usize,
    cancelled: Arc<AtomicBool>,
}

/// Owns a lazily started worker and the identity of its single in-flight job.
#[derive(Default)]
pub(crate) struct SyntaxWorker {
    worker: Option<Worker>,
    pending: Option<Pending>,
    next_id: u64,
}

impl SyntaxWorker {
    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Lets a newly focused file obtain its first colors ahead of another job.
    pub(crate) fn prioritize(&self, document: &SyntaxDocument) {
        if document.loading()
            && let Some(pending) = &self.pending
            && document.pending != Some(pending.id)
        {
            pending.cancelled.store(true, Ordering::Relaxed);
        }
    }

    /// Takes the next preview or final result without blocking the application loop.
    pub(crate) fn poll(&mut self) -> Option<Completion> {
        let pending = self.pending.as_ref()?;
        let progress = match self.worker.as_ref()?.results.try_recv() {
            Ok(progress) => progress,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                self.worker = None;
                Progress::Finished(None)
            }
        };
        let result = Completion {
            id: pending.id,
            revision: pending.revision,
            progress,
        };
        if !matches!(result.progress, Progress::FirstScreen(_)) {
            self.pending = None;
        }
        Some(result)
    }

    /// Starts work for an unprepared or changed buffer when the worker is idle.
    ///
    /// Returns whether a job started or the view changed through plain-text
    /// fallback. Initial loads can start even while edit updates are debounced.
    /// The terminal height bounds the logical rows needed for the first screen.
    pub(crate) fn submit(
        &mut self,
        path: &Path,
        buffer: &mut TextBuffer,
        document: &mut SyntaxDocument,
        allow_edits: bool,
        terminal_height: u16,
    ) -> bool {
        if self.busy() || (!document.loading() && !allow_edits) {
            return false;
        }
        let Some(changed) = buffer.change_start() else {
            return false;
        };
        let text = buffer.as_str();
        let oversized = text.len() > MAX_HIGHLIGHT_BYTES;
        let text = if oversized {
            // Only grammar detection needs a sample for files outside the color
            // budget. Cut after the first-line limit even at a Unicode boundary.
            &text[..text.floor_char_boundary(MAX_LINE_BYTES + 4)]
        } else {
            text
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let request = Request {
            path: path.to_owned(),
            text: text.to_owned(),
            oversized,
            previous: document.snapshot.clone(),
            changed,
            first_screen_rows: (!document.complete).then_some(usize::from(terminal_height.max(1))),
            cancelled: cancelled.clone(),
        };
        if self.worker.is_none() {
            self.worker = Worker::start();
        }
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.requests.send(request).is_ok())
        {
            self.next_id = self.next_id.wrapping_add(1);
            self.pending = Some(Pending {
                id: self.next_id,
                revision: buffer.revision(),
                cancelled,
            });
            document.pending = Some(self.next_id);
        } else {
            self.worker = None;
            document.publish(buffer, None);
        }
        true
    }
}
