//! Classifies surviving logical lines against the last committed file contents.
//!
//! Replacements mark the paired lines as modified and any surplus lines as
//! added. Pure deletions have no line in the current buffer to mark.
//! Comparison works on logical lines, so wrapping the current document does
//! not affect the result.

use std::{
    ops::Range,
    time::{Duration, Instant},
};

use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

const MAX_DIFF_LINES: usize = 250_000;
const DIFF_BUDGET: Duration = Duration::from_millis(150);

/// A contiguous range of changed zero-based logical lines in the current file.
pub(crate) struct LineChange {
    pub(crate) lines: Range<usize>,
    pub(crate) kind: ChangeKind,
}

/// Distinguishes newly inserted lines from replacements of existing lines.
pub(crate) enum ChangeKind {
    Added,
    Modified,
}

/// Compares editor text with a Git blob, ignoring differences in newline style.
///
/// An empty baseline also classifies new files. The returned ranges are sorted
/// and disjoint so the UI can find visible marks without scanning the diff.
/// An unchanged file or a comparison exceeding the line limit produces no
/// marks. The diff algorithm receives a deadline to bound background work.
pub(crate) fn compare(before: &str, current: &str) -> Vec<LineChange> {
    if before.is_empty() {
        let count = current.lines().count();
        return (count > 0)
            .then_some(LineChange {
                lines: 0..count,
                kind: ChangeKind::Added,
            })
            .into_iter()
            .collect();
    }
    if before == current {
        return Vec::new();
    }

    let old: Vec<_> = before.lines().take(MAX_DIFF_LINES + 1).collect();
    let new: Vec<_> = current.lines().take(MAX_DIFF_LINES + 1).collect();
    if old.len().max(new.len()) > MAX_DIFF_LINES {
        return Vec::new();
    }
    let mut changes = Vec::new();
    for op in capture_diff_slices_deadline(
        Algorithm::Histogram,
        &old,
        &new,
        Some(Instant::now() + DIFF_BUDGET),
    ) {
        let start = op.new_range().start;
        let end = op.new_range().end;
        let modified_end = match op {
            DiffOp::Replace {
                old_len, new_len, ..
            } => start + old_len.min(new_len),
            DiffOp::Insert { .. } => start,
            _ => continue,
        };
        if start < modified_end {
            changes.push(LineChange {
                lines: start..modified_end,
                kind: ChangeKind::Modified,
            });
        }
        if modified_end < end {
            changes.push(LineChange {
                lines: modified_end..end,
                kind: ChangeKind::Added,
            });
        }
    }
    changes
}
