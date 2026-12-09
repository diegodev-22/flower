//! Stores undo and redo history for a single text buffer.
//!
//! Entries contain only the replaced text and the selection on either side of
//! the change. The text buffer replays those replacements and restores the
//! saved selection; history itself does not modify the document.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const MAX_EDITS: usize = 512;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const TYPING_PAUSE: Duration = Duration::from_millis(600);

/// A caret offset and an optional selection anchor, both in UTF-8 bytes.
pub(super) type Selection = (usize, Option<usize>);

/// A text replacement together with the selection before and after it.
///
/// For redo, `start` and the length of `before` identify the range to replace.
/// For undo, the range starts at the same byte offset and uses the length of
/// `after` instead.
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

/// Tracks reversible edits and the text-byte cost of the undo stack.
///
/// The byte budget counts the lengths of the stored strings, not their
/// allocation capacity. Undo and redo transfer entries between stacks.
#[derive(Default)]
pub(super) struct History {
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
    undo_bytes: usize,
    last_typed: Option<Instant>,
}

impl History {
    /// Ends the current typing group without adding an undo entry.
    ///
    /// Call this after navigation or a selection change that should separate
    /// two otherwise adjacent insertions.
    pub(super) fn break_typing(&mut self) {
        self.last_typed = None;
    }

    /// Records an edit and discards the redo branch.
    ///
    /// `typed` marks edits eligible for grouping. An insertion can join the
    /// latest entry if it replaces no text, has no anchor before the edit,
    /// follows the last recorded typed insertion by less than [`TYPING_PAUSE`],
    /// and starts immediately after the text already recorded in that entry.
    /// The merged entry keeps the original pre-edit selection.
    ///
    /// Evicts the oldest undo entries to satisfy the entry and byte limits,
    /// retaining the newest entry even if it alone exceeds the byte budget.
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

    /// Transfers the latest entry from the selected stack and borrows it for replay.
    ///
    /// `redo` takes an entry from redo; otherwise it takes one from undo.
    /// Returns `None` if that stack is empty. Either direction ends the current
    /// typing group, including when there is nothing to replay.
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
