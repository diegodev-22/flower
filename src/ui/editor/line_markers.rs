//! Draws Git changes beside line numbers and on the vertical scrollbar.
//!
//! The change list is expressed in logical lines. The viewport maps it to
//! visual rows so the same changes remain visible with wrapping enabled.

use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::Color,
};

use crate::editor::{
    line_changes::{ChangeKind, LineChange},
    viewport::Viewport,
};

use crate::ui::{SCROLL_TRACK, TERMINAL_STYLE};

const MARK: &str = "┃";
const ADDED: Color = Color::Rgb(115, 201, 145);
const MODIFIED: Color = Color::Rgb(246, 214, 113);

/// Marks a visible source row in the last cell of the line-number gutter.
pub(super) fn draw_gutter(
    frame: &mut Frame<'_>,
    cell: Position,
    line: usize,
    changes: &[LineChange],
) {
    if let Some(change) = changes_from(changes, line)
        .first()
        .filter(|change| change.lines.contains(&line))
    {
        frame.buffer_mut()[(cell.x, cell.y)]
            .set_symbol(MARK)
            .set_style(TERMINAL_STYLE.fg(color(&change.kind)));
    }
}

/// Marks the document rows represented by each track cell without moving the thumb.
///
/// Short documents align with the visible text, while long ones compress to
/// the track height. If both kinds map to the same cell, show the modification.
pub(super) fn draw_track(
    frame: &mut Frame<'_>,
    track: Rect,
    thumb: Rect,
    viewport: &Viewport,
    changes: &[LineChange],
) {
    if changes.is_empty() {
        return;
    }
    let height = usize::from(track.height);
    let span = viewport.row_count.max(height);
    let document_row = |offset: usize| (offset as u64 * span as u64 / height as u64) as usize;
    for offset in 0..height {
        let start = document_row(offset);
        if start >= viewport.row_count {
            break;
        }
        let end = document_row(offset + 1).min(viewport.row_count);
        let first_line = viewport.row(start).line;
        let last_line = viewport.row(end - 1).line;
        let Some(change) = changes_from(changes, first_line)
            .iter()
            .take_while(|change| change.lines.start <= last_line)
            .max_by_key(|change| matches!(change.kind, ChangeKind::Modified))
        else {
            continue;
        };
        let y = track.y + offset as u16;
        let mut style = TERMINAL_STYLE.fg(color(&change.kind));
        if thumb.contains((track.x, y).into()) {
            // A neutral background keeps the thumb visible without inverting the mark.
            style = style.bg(SCROLL_TRACK);
        }
        frame.buffer_mut()[(track.x, y)]
            .set_symbol(MARK)
            .set_style(style);
    }
}

fn changes_from(changes: &[LineChange], line: usize) -> &[LineChange] {
    &changes[changes.partition_point(|change| change.lines.end <= line)..]
}

fn color(kind: &ChangeKind) -> Color {
    match kind {
        ChangeKind::Added => ADDED,
        ChangeKind::Modified => MODIFIED,
    }
}
