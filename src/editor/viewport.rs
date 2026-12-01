//! Maps display rows to logical lines without modifying document bytes.
//!
//! Wrap boundaries preserve graphemes and use the original logical tab stops,
//! so cursor movement, mouse input, highlighting, and rendering agree. Wrapped
//! continuations can add visual padding to match the logical line's indentation.

use unicode_segmentation::UnicodeSegmentation;

use super::text::{TextBuffer, display_width, grapheme_width, single_cell_ascii};

/// A visual line identified by its logical line and display-column range.
#[derive(Clone, Copy)]
pub(crate) struct VisualRow {
    pub(crate) line: usize,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) byte_start: usize,
    /// Virtual cells before the first grapheme on a continuation.
    pub(crate) indent: usize,
    pub(crate) continues: bool,
}

impl VisualRow {
    /// Maps a screen column within the text area to a logical column in this row.
    ///
    /// The virtual indent maps to the first grapheme of the continuation.
    pub(crate) fn column(self, offset: usize) -> usize {
        self.start
            .saturating_add(offset.saturating_sub(self.indent))
            .min(self.end - usize::from(self.continues))
    }
}

/// Caches the measured buffer for the last wrap width and edit revision.
#[derive(Default)]
pub(crate) struct Viewport {
    key: Option<(usize, Option<usize>)>,
    breaks: Vec<WrapBreak>,
    pub(crate) content_width: usize,
    pub(crate) row_count: usize,
}

/// Only continuation rows need an entry; ordinary lines retain their order.
struct WrapBreak {
    row: usize,
    line: usize,
    column: usize,
    byte: usize,
    indent: usize,
}

impl Viewport {
    /// Reflows only when the buffer or its wrap width changes.
    pub(crate) fn update(&mut self, buffer: &TextBuffer, wrap: Option<usize>) {
        let key = (buffer.revision(), wrap);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.breaks.clear();
        self.content_width = 0;
        self.row_count = 0;
        for (line, (_, text)) in buffer.lines().enumerate() {
            if let Some(width) = wrap {
                self.wrap_line(line, text, width.max(1));
            } else {
                self.content_width = self.content_width.max(display_width(text) + 1);
            }
            self.row_count = line + 1;
        }
        self.row_count += self.breaks.len();
    }

    pub(crate) fn row(&self, index: usize) -> VisualRow {
        let count = self.breaks.partition_point(|entry| entry.row <= index);
        let start = self.breaks[..count]
            .last()
            .filter(|entry| entry.row == index);
        let end = self
            .breaks
            .get(count)
            .filter(|entry| entry.row == index.saturating_add(1));
        VisualRow {
            line: index - count,
            start: start.map_or(0, |entry| entry.column),
            byte_start: start.map_or(0, |entry| entry.byte),
            indent: start.map_or(0, |entry| entry.indent),
            end: end.map_or(usize::MAX, |entry| entry.column),
            continues: end.is_some(),
        }
    }

    /// Maps a logical caret to its display row and the column within that row.
    pub(crate) fn caret(&self, line: usize, column: usize) -> (usize, usize) {
        let count = self
            .breaks
            .partition_point(|entry| (entry.line, entry.column) <= (line, column));
        let start = self.breaks[..count]
            .last()
            .filter(|entry| entry.line == line);
        let screen_column = start.map_or(column, |entry| column - entry.column + entry.indent);
        (line + count, screen_column)
    }

    pub(crate) fn is_wrapped(&self) -> bool {
        self.key.is_some_and(|(_, wrap)| wrap.is_some())
    }

    fn wrap_line(&mut self, line: usize, text: &str, width: usize) {
        let unindented = text.trim_start_matches([' ', '\t']);
        let indent = display_width(&text[..text.len() - unindented.len()]);
        // Leave room for a wide character and avoid padding whitespace-only lines.
        let indent = if unindented.is_empty() || indent > width.saturating_sub(2) {
            0
        } else {
            indent
        };
        if single_cell_ascii(text) {
            for start in (width..text.len()).step_by(width - indent) {
                self.push_break(line, start, start, indent);
            }
        } else {
            let mut start = 0;
            let mut end = 0;
            let mut capacity = width;
            for (byte, grapheme) in text.grapheme_indices(true) {
                let cells = grapheme_width(grapheme, end);
                if end > start && end - start + cells > capacity {
                    // A tab can need more cells than fit after the padding.
                    let row_indent = if cells > width - indent { 0 } else { indent };
                    start = end;
                    capacity = width - row_indent;
                    self.push_break(line, start, byte, row_indent);
                }
                end += cells;
            }
        }
    }

    fn push_break(&mut self, line: usize, column: usize, byte: usize, indent: usize) {
        self.breaks.push(WrapBreak {
            row: line + self.breaks.len() + 1,
            line,
            column,
            byte,
            indent,
        });
    }
}
