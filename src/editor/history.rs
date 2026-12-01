//! Keeps bounded, reversible edits for one buffer without copying the document.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const MAX_EDITS: usize = 512;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const TYPING_PAUSE: Duration = Duration::from_millis(600);

/// A caret and selection anchor, both measured in document bytes.
pub(super) type Selection = (usize, Option<usize>);

/// A replacement and the selection on either side of it.
pub(super) struct Edit {
    pub(super) start: usize,
    pub(super) before: String,
    pub(super) after: String,
    pub(super) before_selection: Selection,
    pub(super) after_selection: Selection,
}

impl Edit {
    fn size(&self) -> usize {
        self.before.len() + self.after.len()
    }
}

#[derive(Default)]
pub(super) struct History {
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
    undo_bytes: usize,
    last_typed: Option<Instant>,
}

impl History {
    /// Starts a new undo step even if the next character is typed immediately.
    pub(super) fn break_typing(&mut self) {
        self.last_typed = None;
    }

    /// Records an edit; consecutive ordinary insertions may form one typing step.
    pub(super) fn record(&mut self, edit: Edit, typed: bool) {
        self.redo.clear();
        self.undo_bytes += edit.size();
        let now = Instant::now();
        let merge = typed
            && edit.before.is_empty()
            && edit.before_selection.1.is_none()
            && self
                .last_typed
                .is_some_and(|last| now - last < TYPING_PAUSE);
        self.last_typed = (typed && edit.before.is_empty()).then_some(now);
        if merge
            && let Some(previous) = self.undo.back_mut()
            && previous.start + previous.after.len() == edit.start
        {
            previous.after.push_str(&edit.after);
            previous.after_selection = edit.after_selection;
        } else {
            self.undo.push_back(edit);
        }
        // Always retain the newest edit, even for an unusually large paste.
        while self.undo.len() > MAX_EDITS || (self.undo_bytes > MAX_BYTES && self.undo.len() > 1) {
            if let Some(oldest) = self.undo.pop_front() {
                self.undo_bytes -= oldest.size();
            }
        }
    }

    /// Moves an edit to the opposite stack and returns it for replay.
    pub(super) fn step(&mut self, redo: bool) -> Option<&Edit> {
        self.break_typing();
        if redo {
            let edit = self.redo.pop()?;
            self.undo_bytes += edit.size();
            self.undo.push_back(edit);
            self.undo.back()
        } else {
            let edit = self.undo.pop_back()?;
            self.undo_bytes -= edit.size();
            self.redo.push(edit);
            self.redo.last()
        }
    }
}
