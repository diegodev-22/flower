//! Draws Git changes beside line numbers and on the vertical scrollbar.

use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::{Color, Modifier},
};

use crate::editor::{
    line_changes::{ChangeKind, LineChange},
    viewport::Viewport,
};

use crate::ui::TERMINAL_STYLE;

/// Marks a visible source row in the last cell of the line-number gutter.
pub(super) fn draw_gutter(
    frame: &mut Frame<'_>,
    cell: Position,
    line: usize,
    changes: &[LineChange],
    color: Color,
) {
    if let Some(change) = changes_from(changes, line)
        .first()
        .filter(|change| change.lines.contains(&line))
    {
        frame.buffer_mut()[(cell.x, cell.y)]
            .set_symbol(symbol(&change.kind))
            .set_style(TERMINAL_STYLE.fg(color));
    }
}

/// Marks the document rows represented by each track cell without moving the thumb.
///
/// Short documents align with the visible text, while long ones compress to
/// the track height. If both kinds map to the same cell, use a combined mark.
pub(super) fn draw_track(
    frame: &mut Frame<'_>,
    track: Rect,
    thumb: Rect,
    viewport: &Viewport,
    changes: &[LineChange],
    color: Color,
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
        let mut added = false;
        let mut modified = false;
        for change in changes_from(changes, first_line) {
            if change.lines.start > last_line {
                break;
            }
            match change.kind {
                ChangeKind::Added => added = true,
                ChangeKind::Modified => modified = true,
            }
            if added && modified {
                break;
            }
        }
        let symbol = match (added, modified) {
            (true, true) => "╋",
            (true, false) => symbol(&ChangeKind::Added),
            (false, true) => symbol(&ChangeKind::Modified),
            (false, false) => continue,
        };
        let y = track.y + offset as u16;
        let mut style = TERMINAL_STYLE.fg(color);
        if thumb.contains((track.x, y).into()) {
            // Keep the thumb recognizable when a change occupies its cell.
            style = style.add_modifier(Modifier::REVERSED);
        }
        frame.buffer_mut()[(track.x, y)]
            .set_symbol(symbol)
            .set_style(style);
    }
}

fn changes_from(changes: &[LineChange], line: usize) -> &[LineChange] {
    &changes[changes.partition_point(|change| change.lines.end <= line)..]
}

fn symbol(kind: &ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "┃",
        ChangeKind::Modified => "╏",
    }
}
