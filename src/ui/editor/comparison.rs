//! Renders an aligned, read-only comparison in the editor's content area.
//!
//! Both revisions use the same scroll origins so corresponding diff rows
//! stay aligned. Narrow layouts stack the revisions instead of hiding one.

use ratatui::{layout::Rect, style::Style};

use crate::{
    app::{ComparisonSource, DiffLine, EditorSide, GitComparison},
    editor::syntax::SyntaxRun,
    i18n::Language,
};

use super::MIN_SPLIT_EDITOR_WIDTH;
use crate::ui::{
    Axis, EditorViewTarget, Screen, UiFrame, label, pane_scrollbar, row,
    source_control::truncate_end, style, text::TextLine,
};

/// Draws both revisions and records their scroll targets and close button.
///
/// Scroll offsets are clamped to the area available after titles, gutters,
/// and scrollbar space have been reserved.
pub(super) fn draw(
    frame: &mut UiFrame<'_, '_>,
    diff: &mut GitComparison,
    area: Rect,
    language: Language,
    border: Style,
    show_numbers: bool,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    if area.is_empty() {
        return;
    }
    let close_width = area.width.min(3);
    let close = Rect::new(area.right() - close_width, area.y, close_width, 1);
    screen.comparison_close = close;
    label(
        frame,
        close,
        if close_width == 3 { " × " } else { "×" },
        style(palette.text, palette.bar),
    );
    let title = Rect::new(area.x, area.y, area.width - close_width, 1);
    let name = diff.file.path.to_string_lossy();
    let path = diff.file.old_path.as_ref().map_or_else(
        || name.into_owned(),
        |old| {
            format!(
                "{} → {}",
                old.to_string_lossy(),
                diff.file.path.to_string_lossy()
            )
        },
    );
    let (text, headings) = match &diff.source {
        ComparisonSource::Commit { hash } => {
            let hash = &hash[..hash.len().min(7)];
            (
                format!(" {} {hash} · {path}", diff.file.status),
                ["git-comparison-before", "git-comparison-after"],
            )
        }
        ComparisonSource::WorkingTree => (
            format!(
                " {} {} · {path}",
                diff.file.status,
                language.text("git-comparison-working-tree")
            ),
            ["git-comparison-head", "git-comparison-after-working-tree"],
        ),
    };
    label(
        frame,
        title,
        &truncate_end(&text, title.width),
        style(palette.text, palette.bar),
    );

    let mut body = Rect::new(area.x, area.y + 1, area.width, area.height - 1);
    if let Some(message) = diff.notice {
        label(
            frame,
            row(body, 0),
            &language.text(message),
            palette.canvas().fg(palette.muted),
        );
        if diff.rows.is_empty() || body.height == 0 {
            return;
        }
        body.y += 1;
        body.height -= 1;
    }
    if body.is_empty() {
        return;
    }
    let panes = if body.width > MIN_SPLIT_EDITOR_WIDTH * 2 {
        let left = (body.width - 1) / 2;
        for y in body.y..body.bottom() {
            label(frame, Rect::new(body.x + left, y, 1, 1), "│", border);
        }
        [
            Rect::new(body.x, body.y, left, body.height),
            Rect::new(
                body.x + left + 1,
                body.y,
                body.width - left - 1,
                body.height,
            ),
        ]
    } else {
        // Keep both revisions available when the editor is too narrow to split.
        let height = body.height.saturating_sub(1) / 2;
        [
            Rect::new(body.x, body.y, body.width, height),
            Rect::new(body.x, body.y + height + 1, body.width, height),
        ]
    };
    let [old, new] = panes;
    let gutters = [0, 1].map(|side| {
        let width = if show_numbers {
            diff.digits[side] as u16 + 3
        } else {
            1 // Keep the +/− change markers.
        };
        width.min(panes[side].width.saturating_sub(2))
    });
    let widths = [0, 1].map(|side| panes[side].width.saturating_sub(gutters[side] + 1));
    let left_limit = diff.widths[0]
        .saturating_sub(usize::from(widths[0]))
        .max(diff.widths[1].saturating_sub(usize::from(widths[1])));
    diff.left = diff.left.min(left_limit);
    let height = old.height.min(new.height).saturating_sub(1);
    let horizontal = left_limit > 0 && height >= 2 && widths.into_iter().all(|width| width >= 2);
    let height = height - u16::from(horizontal);
    let last = diff.rows.len().saturating_sub(usize::from(height).max(1));
    diff.top = diff.top.min(last);

    for (index, (side, heading)) in [EditorSide::Primary, EditorSide::Secondary]
        .into_iter()
        .zip(headings)
        .enumerate()
    {
        let pane = panes[index];
        let heading = format!(" {}", language.text(heading));
        label(
            frame,
            row(pane, 0),
            &heading,
            style(palette.text, palette.bar),
        );
        let text = Rect::new(pane.x + gutters[index], pane.y + 1, widths[index], height);
        let mut target = EditorViewTarget {
            side,
            area: pane,
            text,
            left_limit,
            preview_last: Some(last),
            ..EditorViewTarget::default()
        };
        if last > 0 && height >= 2 && pane.width >= 2 {
            let track = Rect::new(pane.right() - 1, text.y, 1, height);
            target.scroll = pane_scrollbar(frame, track, Axis::Vertical, diff.top, last);
            draw_change_track(frame, track, target.scroll.thumb, &diff.rows, index);
        }
        if horizontal {
            let track = Rect::new(text.x, text.bottom(), text.width, 1);
            target.horizontal =
                pane_scrollbar(frame, track, Axis::Horizontal, diff.left, left_limit);
        }
        for (offset, pair) in diff
            .rows
            .iter()
            .skip(diff.top)
            .take(height.into())
            .enumerate()
        {
            let code = row(text, offset as u16);
            let gutter = Rect::new(pane.x, code.y, gutters[index], 1);
            let line = pair[index].as_ref();
            let syntax = line.map_or(&[][..], |line| diff.syntax_line(index, line.number));
            draw_line(frame, gutter, code, line, syntax, index, diff.left);
        }
        screen.editor_views.push(target);
    }
}

/// Marks changed rows on each read-only revision's scrollbar.
///
/// Aligned diff rows are compressed to the track height; old and new revisions
/// use their respective removal and addition colors without moving the thumb.
fn draw_change_track(
    frame: &mut UiFrame<'_, '_>,
    track: Rect,
    thumb: Rect,
    rows: &[[Option<DiffLine>; 2]],
    side: usize,
) {
    if rows.is_empty() || track.height == 0 {
        return;
    }
    let palette = frame.palette;
    let height = usize::from(track.height);
    let span = rows.len().max(height);
    let row_at = |offset: usize| (offset as u64 * span as u64 / height as u64) as usize;
    let mark_style = if side == 0 {
        palette.diff_removed
    } else {
        palette.diff_added
    };
    for offset in 0..height {
        let start = row_at(offset);
        let end = row_at(offset + 1).min(rows.len());
        if !rows.get(start..end).is_some_and(|rows| {
            rows.iter()
                .any(|row| row[side].as_ref().is_some_and(|line| line.changed))
        }) {
            continue;
        }
        let y = track.y + offset as u16;
        let point = (track.x, y);
        let style = if thumb.contains(point.into()) {
            // Preserve a neutral thumb background while keeping the change visible.
            mark_style.bg(palette.scroll_track)
        } else {
            mark_style
        };
        frame.buffer_mut()[point].set_symbol("┃").set_style(style);
    }
}

fn draw_line(
    frame: &mut UiFrame<'_, '_>,
    gutter: Rect,
    code: Rect,
    line: Option<&DiffLine>,
    syntax: &[SyntaxRun],
    side: usize,
    left: usize,
) {
    let palette = frame.palette;
    let Some(line) = line else {
        let gap = Rect::new(gutter.x, code.y, gutter.width + code.width, 1);
        frame
            .buffer_mut()
            .set_style(gap, Style::new().bg(palette.bar));
        return;
    };
    let (marker, colors) = match (line.changed, side) {
        (false, _) => (' ', palette.canvas()),
        (true, 0) => ('-', palette.diff_removed),
        (true, _) => ('+', palette.diff_added),
    };
    let number = if gutter.width > 1 {
        let width = usize::from(gutter.width.saturating_sub(3));
        format!("{marker} {:>width$} ", line.number)
    } else {
        marker.to_string()
    };
    label(
        frame,
        gutter,
        &number,
        if line.changed {
            colors
        } else {
            colors.fg(palette.muted)
        },
    );
    TextLine {
        text: &line.text,
        start: 0,
        line_byte_offset: 0,
        column_origin: 0,
        has_ending: false,
        selection: None,
        syntax,
        left,
        base: colors,
    }
    .draw(frame, code);
}
