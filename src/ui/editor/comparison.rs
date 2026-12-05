//! Renders an aligned, read-only comparison in the editor's content area.
//!
//! Both revisions use the same scroll origins so corresponding diff rows
//! stay aligned. Narrow layouts stack the revisions instead of hiding one.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
};

use crate::{
    app::{CommitComparison, DiffLine, EditorSide},
    editor::syntax::SyntaxRun,
    i18n::Language,
};

use super::MIN_SPLIT_EDITOR_WIDTH;
use crate::ui::{
    Axis, BAR, EditorViewTarget, MUTED, Screen, TERMINAL_STYLE, TEXT, label, pane_scrollbar, row,
    source_control::truncate_end, style, text::TextLine,
};

/// Draws both revisions and records their scroll targets and close button.
///
/// Scroll offsets are clamped to the area available after titles, gutters,
/// and scrollbar space have been reserved.
pub(super) fn draw(
    frame: &mut Frame<'_>,
    diff: &mut CommitComparison,
    area: Rect,
    language: Language,
    border: Style,
    show_numbers: bool,
    screen: &mut Screen,
) {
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
        style(TEXT, BAR),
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
    let hash = &diff.hash[..diff.hash.len().min(7)];
    let text = format!(" {} {hash} · {path}", diff.file.status);
    label(
        frame,
        title,
        &truncate_end(&text, title.width),
        style(TEXT, BAR),
    );

    let mut body = Rect::new(area.x, area.y + 1, area.width, area.height - 1);
    if let Some(message) = diff.notice {
        label(
            frame,
            row(body, 0),
            &language.text(message),
            TERMINAL_STYLE.fg(MUTED),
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

    for (index, (side, heading)) in [
        (EditorSide::Primary, "git-comparison-before"),
        (EditorSide::Secondary, "git-comparison-after"),
    ]
    .into_iter()
    .enumerate()
    {
        let pane = panes[index];
        let heading = format!(" {}", language.text(heading));
        label(frame, row(pane, 0), &heading, style(TEXT, BAR));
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

fn draw_line(
    frame: &mut Frame<'_>,
    gutter: Rect,
    code: Rect,
    line: Option<&DiffLine>,
    syntax: &[SyntaxRun],
    side: usize,
    left: usize,
) {
    let Some(line) = line else {
        let gap = Rect::new(gutter.x, code.y, gutter.width + code.width, 1);
        frame
            .buffer_mut()
            .set_style(gap, Style::new().bg(Color::Rgb(30, 30, 30)));
        return;
    };
    let (marker, colors) = match (line.changed, side) {
        (false, _) => (' ', TERMINAL_STYLE),
        (true, 0) => (
            '-',
            style(Color::Rgb(255, 163, 166), Color::Rgb(60, 27, 29)),
        ),
        (true, _) => (
            '+',
            style(Color::Rgb(145, 222, 163), Color::Rgb(23, 52, 33)),
        ),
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
            colors.fg(MUTED)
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
