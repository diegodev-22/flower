//! Schedules Git baseline reads and editor line comparisons off the UI thread.
//!
//! Only source tabs selected in an editor group request work, with at most one
//! job in flight. Baseline reads and text comparisons are separate stages.
//! Buffer revisions prevent a comparison from marking unrelated lines after
//! a subsequent edit.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use crate::editor::{
    MAX_FILE_BYTES,
    line_changes::{self, LineChange},
};

use super::{
    App, Tab,
    editor_tabs::TextTab,
    source_control::{LineBaseline, read_line_baseline},
};

const BASELINE_INTERVAL: Duration = Duration::from_secs(2);

/// Caches a tab's Git baseline and the marks for its last compared revision.
#[derive(Default)]
pub(crate) struct DocumentMarkers {
    baseline: LineBaseline,
    next_probe: Option<Instant>,
    compared: Option<(usize, Vec<LineChange>)>,
    pending: bool,
}

enum MarkerUpdate {
    Probe(Option<LineBaseline>),
    Compared(usize, Vec<LineChange>),
}

pub(super) struct MarkerJob {
    path: PathBuf,
    result: Receiver<MarkerUpdate>,
}

impl MarkerJob {
    fn start(path: &Path, work: impl FnOnce() -> MarkerUpdate + Send + 'static) -> Option<Self> {
        let (send, result) = mpsc::channel();
        thread::Builder::new()
            .name("flower-line-markers".into())
            .spawn(move || {
                let _ = send.send(work());
            })
            .ok()?;
        Some(Self {
            path: path.to_owned(),
            result,
        })
    }
}

impl DocumentMarkers {
    /// Returns only ranges computed for the current buffer contents.
    pub(crate) fn changes(&self, revision: usize) -> &[LineChange] {
        self.compared
            .as_ref()
            .filter(|(compared, _)| *compared == revision)
            .map_or(&[], |(_, changes)| changes)
    }
}

impl TextTab {
    /// Refreshes the baseline on its own schedule and debounces text comparisons.
    fn prepare_markers(&mut self, now: Instant, allow_edits: bool) -> Option<MarkerJob> {
        let markers = &mut self.line_markers;
        let path = self.document.path.as_path();
        if markers.next_probe.is_none_or(|deadline| now >= deadline) {
            markers.next_probe = Some(now + BASELINE_INTERVAL);
            let previous = markers.baseline.clone();
            let file = path.to_owned();
            return MarkerJob::start(path, move || {
                let updated = read_line_baseline(&file, previous.clone());
                MarkerUpdate::Probe((previous != updated).then_some(updated))
            });
        }

        let buffer = &self.document.buffer;
        let revision = buffer.revision();
        if !allow_edits
            || markers.baseline.text().is_none()
            || buffer.as_str().len() > MAX_FILE_BYTES
            || markers
                .compared
                .as_ref()
                .is_some_and(|(compared, _)| *compared == revision)
        {
            return None;
        }
        let baseline = markers.baseline.clone();
        let current = buffer.as_str().to_owned();
        MarkerJob::start(path, move || {
            let changes = line_changes::compare(baseline.text().unwrap_or_default(), &current);
            MarkerUpdate::Compared(revision, changes)
        })
    }
}

impl App {
    /// Applies finished work and starts a job for a selected source tab.
    pub(crate) fn update_line_markers(&mut self, now: Instant, allow_edits: bool) -> bool {
        let redraw = self.poll_line_markers();
        if self.marker_job.is_some() || self.git.comparison.is_some() {
            return redraw;
        }
        for side in [self.editor_side, self.editor_side.other()] {
            if self.editor_is_preview(side) {
                continue;
            }
            if let Some(index) = self.editor_tab_index(side)
                && let Some(tab) = self.tabs[index].text_mut()
                && let Some(job) = tab.prepare_markers(now, allow_edits)
            {
                tab.line_markers.pending = true;
                self.marker_job = Some(job);
                break;
            }
        }
        redraw
    }

    /// Reports whether the terminal loop should wake to receive markers.
    pub(crate) fn line_markers_busy(&self) -> bool {
        self.marker_job.is_some()
    }

    fn poll_line_markers(&mut self) -> bool {
        let Some(job) = &self.marker_job else {
            return false;
        };
        let result = job.result.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return false;
        }
        let Some(job) = self.marker_job.take() else {
            return false;
        };
        let Some(tab) = self
            .tabs
            .iter_mut()
            .filter_map(Tab::text_mut)
            .find(|tab| tab.line_markers.pending && tab.document.path == job.path)
        else {
            return false;
        };
        let markers = &mut tab.line_markers;
        markers.pending = false;
        match result {
            Ok(MarkerUpdate::Probe(Some(baseline))) => {
                markers.baseline = baseline;
                markers.compared = None;
                true
            }
            Ok(MarkerUpdate::Compared(revision, changes))
                if tab.document.buffer.revision() == revision =>
            {
                markers.compared = Some((revision, changes));
                true
            }
            _ => false,
        }
    }
}
