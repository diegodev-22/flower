//! Prepares full syntax snapshots away from input and rendering.
//!
//! At most one snapshot is in flight. The application picks the next visible
//! document after each result, so rapid tab switches and edits cannot queue
//! obsolete copies of files.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
};

use super::{MAX_HIGHLIGHT_BYTES, MAX_LINE_BYTES, SyntaxHighlight};
use crate::editor::text::TextBuffer;

/// Keeps the last complete palette visible while an edited revision is parsed.
#[derive(Default)]
pub(crate) struct SyntaxDocument {
    ready: bool,
    snapshot: Option<Arc<SyntaxHighlight>>,
    pending: Option<u64>,
}

impl SyntaxDocument {
    /// Reports whether the first snapshot is still being prepared.
    pub(crate) fn loading(&self) -> bool {
        !self.ready
    }

    /// Returns the most recent complete snapshot, when the file has a grammar.
    pub(crate) fn highlight(&self) -> Option<&SyntaxHighlight> {
        self.snapshot.as_deref()
    }

    /// Installs a completed revision only if it still belongs to this buffer.
    pub(crate) fn accept(&mut self, buffer: &mut TextBuffer, result: Completion) -> bool {
        if self.pending != Some(result.id) {
            return false;
        }
        self.pending = None;
        if buffer.revision() != result.revision {
            return false;
        }
        self.publish(buffer, result.snapshot);
        true
    }

    fn publish(&mut self, buffer: &mut TextBuffer, snapshot: Option<Arc<SyntaxHighlight>>) {
        self.snapshot = snapshot;
        self.ready = true;
        buffer.clear_change();
    }
}

struct Request {
    path: PathBuf,
    text: String,
    oversized: bool,
    previous: Option<Arc<SyntaxHighlight>>,
    changed: usize,
}

/// The result of parsing one document generation and edit revision.
pub(crate) struct Completion {
    id: u64,
    revision: usize,
    snapshot: Option<Arc<SyntaxHighlight>>,
}

impl Completion {
    pub(crate) fn belongs_to(&self, document: &SyntaxDocument) -> bool {
        document.pending == Some(self.id)
    }
}

struct Worker {
    requests: Sender<Request>,
    results: Receiver<Option<Arc<SyntaxHighlight>>>,
}

impl Worker {
    fn start() -> Option<Self> {
        let (requests, work) = mpsc::channel::<Request>();
        let (done, results) = mpsc::channel();
        thread::Builder::new()
            .name("noria-syntax".into())
            .spawn(move || {
                for request in work {
                    let snapshot = SyntaxHighlight::prepare(
                        &request.path,
                        &request.text,
                        request.oversized,
                        request.previous.as_deref(),
                        request.changed,
                    );
                    if done.send(snapshot.map(Arc::new)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { requests, results })
    }
}

/// Owns a lazily started worker and the identity of its single in-flight job.
#[derive(Default)]
pub(crate) struct SyntaxWorker {
    worker: Option<Worker>,
    pending: Option<(u64, usize)>,
    next_id: u64,
}

impl SyntaxWorker {
    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Takes a finished snapshot without blocking the application loop.
    pub(crate) fn poll(&mut self) -> Option<Completion> {
        let (id, revision) = self.pending?;
        let snapshot = match self.worker.as_ref()?.results.try_recv() {
            Ok(snapshot) => snapshot,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                self.worker = None;
                None
            }
        };
        self.pending = None;
        Some(Completion {
            id,
            revision,
            snapshot,
        })
    }

    /// Starts work for an unprepared or changed buffer when the worker is idle.
    ///
    /// Returns whether a job started or the view changed through plain-text
    /// fallback. Initial loads can start even while edit updates are debounced.
    pub(crate) fn submit(
        &mut self,
        path: &Path,
        buffer: &mut TextBuffer,
        document: &mut SyntaxDocument,
        allow_edits: bool,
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
        let request = Request {
            path: path.to_owned(),
            text: text.to_owned(),
            oversized,
            previous: document.snapshot.clone(),
            changed,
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
            self.pending = Some((self.next_id, buffer.revision()));
            document.pending = Some(self.next_id);
        } else {
            self.worker = None;
            document.publish(buffer, None);
        }
        true
    }
}
