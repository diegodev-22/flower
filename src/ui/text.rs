//! Renders editable text and wraps styled display text in terminal cells.
//!
//! Selection uses document byte offsets, whereas syntax runs use byte
//! offsets within a logical line. Clipping works in terminal cells, so a
//! selected tab or wide grapheme stays aligned when partially visible.

use std::ops::Range;

use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
};
use unicode_segmentation::UnicodeSegmentation;

use crate::editor::{
    syntax::{SyntaxColor, SyntaxRun},
    text::{display_width, display_width_from, single_cell_ascii, visible_graphemes},
};

use super::{UiFrame, style};

/// A logical line or wrapped fragment and the coordinates used to style it.
///
/// `start` and `line_byte_offset` locate the fragment in the document and
/// logical line, respectively. `column_origin` and `left` use logical
/// display columns so tabs keep the same alignment when text wraps or scrolls.
pub(super) struct TextLine<'a> {
    pub(super) text: &'a str,
    pub(super) start: usize,
    pub(super) line_byte_offset: usize,
    pub(super) column_origin: usize,
    pub(super) has_ending: bool,
    pub(super) selection: Option<&'a Range<usize>>,
    pub(super) syntax: &'a [SyntaxRun],
    pub(super) left: usize,
    pub(super) base: Style,
}

impl TextLine<'_> {
    /// Draws the horizontally visible cells with syntax and selection styles.
    pub(super) fn draw(self, frame: &mut UiFrame<'_, '_>, area: Rect) {
        let palette = frame.palette;
        let width = usize::from(area.width);
        if width == 0 || area.height == 0 {
            return;
        }
        let is_selected = |offset| {
            self.selection
                .is_some_and(|range| range.contains(&(self.start + offset)))
        };
        let first_run = self
            .syntax
            .partition_point(|run| run.end <= self.line_byte_offset);
        let mut syntax = self.syntax[first_run..].iter().peekable();
        let mut cell_style = |offset| {
            while syntax
                .next_if(|run| run.end <= self.line_byte_offset + offset)
                .is_some()
            {}
            let foreground = syntax
                .peek()
                .filter(|run| run.foreground != SyntaxColor::Plain)
                .map(|run| palette.syntax(run.foreground));
            if is_selected(offset) {
                style(foreground.unwrap_or(palette.text), palette.selection)
            } else if let Some(color) = foreground {
                self.base.fg(color)
            } else {
                self.base
            }
        };
        let buffer = frame.buffer_mut();
        buffer.set_style(area, self.base);
        if self.text.len() <= 2 * width && single_cell_ascii(self.text) {
            // Printable ASCII maps directly to cells. Skip span allocations
            // and a second grapheme scan for the common case in source files.
            let start = self
                .left
                .saturating_sub(self.column_origin)
                .min(self.text.len());
            let end = (start + width).min(self.text.len());
            for (column, &byte) in self.text.as_bytes()[start..end].iter().enumerate() {
                buffer[(area.x + column as u16, area.y)]
                    .set_char(char::from(byte))
                    .set_style(cell_style(start + column));
            }
        } else {
            let mut spans: Vec<Span<'static>> = Vec::new();
            for (offset, symbol) in
                visible_graphemes(self.text, self.column_origin, self.left, width)
            {
                append(&mut spans, &symbol, cell_style(offset));
            }
            buffer.set_line(area.x, area.y, &Line::from(spans), area.width);
        }
        if self.has_ending && is_selected(self.text.len()) {
            // A line ending occupies no cells; paint one cell to make selected
            // blank lines and selected line breaks visible.
            let end = self.column_origin + display_width_from(self.text, self.column_origin);
            if let Some(column) = end.checked_sub(self.left)
                && column < width
            {
                buffer[(area.x + column as u16, area.y)]
                    .set_char(' ')
                    .set_style(style(palette.text, palette.selection));
            }
        }
    }
}

pub(super) fn append(spans: &mut Vec<Span<'static>>, text: &str, style: Style) {
    if let Some(last) = spans.last_mut().filter(|last| last.style == style) {
        last.content.to_mut().push_str(text);
    } else if !text.is_empty() {
        spans.push(Span::styled(text.to_owned(), style));
    }
}

/// Wraps sanitized text at word boundaries, splitting oversized words by grapheme.
pub(super) fn wrap_line(line: &Line<'static>, width: usize, rows: &mut Vec<Line<'static>>) {
    if line
        .spans
        .iter()
        .map(|span| display_width(&span.content))
        .sum::<usize>()
        <= width
    {
        rows.push(line.clone());
        return;
    }
    let mut column = 0;
    let mut current = Vec::new();
    for span in &line.spans {
        for word in span.content.split_word_bounds() {
            let cells = display_width(word);
            if column + cells <= width {
                append(&mut current, word, span.style);
                column += cells;
                continue;
            }
            if cells <= width && column > 0 && !word.trim().is_empty() {
                rows.push(Line::from(std::mem::take(&mut current)));
                append(&mut current, word, span.style);
                column = cells;
                continue;
            }
            for grapheme in word.graphemes(true) {
                let cells = display_width(grapheme);
                if column + cells > width {
                    rows.push(Line::from(std::mem::take(&mut current)));
                    column = 0;
                    if grapheme == " " {
                        continue;
                    }
                }
                append(&mut current, grapheme, span.style);
                column += cells;
            }
        }
    }
    if !current.is_empty() {
        rows.push(Line::from(current));
    }
}
