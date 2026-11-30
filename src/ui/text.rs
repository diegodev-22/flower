//! Renders editable text with selection and per-grapheme foreground colors.
//!
//! Selection and syntax ranges are byte offsets into the whole buffer.
//! Clipping works in terminal cells, so a selected tab or wide grapheme stays
//! aligned even when only part of it is visible.

use std::ops::Range;

use ratatui::{
    Frame,
    layout::Rect,
    style::Color,
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::editor::{
    syntax::SyntaxRun,
    text::{display_width, visible_graphemes},
};

use super::{TEXT, style};

const SELECTION_BG: Color = Color::Rgb(64, 64, 64);

/// One editable line and the byte range used to style its selection.
pub(super) struct TextLine<'a> {
    pub(super) text: &'a str,
    pub(super) start: usize,
    pub(super) has_ending: bool,
    pub(super) selection: Option<&'a Range<usize>>,
    pub(super) syntax: &'a [SyntaxRun],
    pub(super) left: usize,
    pub(super) background: Color,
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
        for (offset, symbol) in visible_graphemes(self.text, self.left, width) {
            while syntax.next_if(|run| run.end <= offset).is_some() {}
            let foreground = syntax.peek().map_or(TEXT, |run| {
                let [r, g, b] = run.foreground;
                Color::Rgb(r, g, b)
            });
            let background = if is_selected(offset) {
                SELECTION_BG
            } else {
                self.background
            };
            append(&mut spans, &symbol, foreground, background);
        }
        if self.has_ending && is_selected(self.text.len()) {
            // A line ending occupies no cells; paint one cell to make selected
            // blank lines and selected line breaks visible.
            let end = display_width(self.text);
            if end
                .checked_sub(self.left)
                .is_some_and(|column| column < width)
            {
                append(&mut spans, " ", TEXT, SELECTION_BG);
            }
        }
        frame.render_widget(
            Paragraph::new(Line::from(spans)).style(style(TEXT, self.background)),
            area,
        );
    }
}

fn append(spans: &mut Vec<Span<'static>>, text: &str, foreground: Color, background: Color) {
    let style = style(foreground, background);
    if let Some(last) = spans.last_mut().filter(|last| last.style == style) {
        last.content.to_mut().push_str(text);
    } else {
        spans.push(Span::styled(text.to_owned(), style));
    }
}
