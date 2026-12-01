//! Renders editable text with selection and per-grapheme foreground colors.
//!
//! Selection and syntax ranges are byte offsets into the whole buffer.
//! Clipping works in terminal cells, so a selected tab or wide grapheme stays
//! aligned even when only part of it is visible.

use std::ops::Range;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
};

use crate::editor::{
    syntax::SyntaxRun,
    text::{display_width_from, visible_graphemes},
};

use super::{TEXT, style};

const SELECTION_BG: Color = Color::Rgb(64, 64, 64);

/// One editable line and the byte range used to style its selection.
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
    pub(super) fn draw(self, frame: &mut Frame<'_>, area: Rect) {
        let width = usize::from(area.width);
        if width == 0 || area.height == 0 {
            return;
        }
        let is_selected = |offset| {
            self.selection
                .is_some_and(|range| range.contains(&(self.start + offset)))
        };
        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut syntax = self.syntax.iter().peekable();
        for (offset, symbol) in visible_graphemes(self.text, self.column_origin, self.left, width) {
            while syntax
                .next_if(|run| run.end <= self.line_byte_offset + offset)
                .is_some()
            {}
            let foreground = syntax.peek().map(|run| {
                let [r, g, b] = run.foreground;
                Color::Rgb(r, g, b)
            });
            let cell_style = if is_selected(offset) {
                style(foreground.unwrap_or(TEXT), SELECTION_BG)
            } else if let Some(color) = foreground {
                self.base.fg(color)
            } else {
                self.base
            };
            append(&mut spans, &symbol, cell_style);
        }
        if self.has_ending && is_selected(self.text.len()) {
            // A line ending occupies no cells; paint one cell to make selected
            // blank lines and selected line breaks visible.
            let end = self.column_origin + display_width_from(self.text, self.column_origin);
            if end
                .checked_sub(self.left)
                .is_some_and(|column| column < width)
            {
                append(&mut spans, " ", style(TEXT, SELECTION_BG));
            }
        }
        // This is already a single clipped display row; no paragraph layout is needed.
        let buffer = frame.buffer_mut();
        buffer.set_style(area, self.base);
        buffer.set_line(area.x, area.y, &Line::from(spans), area.width);
    }
}

fn append(spans: &mut Vec<Span<'static>>, text: &str, style: Style) {
    if let Some(last) = spans.last_mut().filter(|last| last.style == style) {
        last.content.to_mut().push_str(text);
    } else {
        spans.push(Span::styled(text.to_owned(), style));
    }
}
