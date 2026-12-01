//! Maps display rows to logical lines without modifying document bytes.
//!
//! Wrap boundaries preserve graphemes and use the original logical tab stops,
//! so cursor movement, mouse input, highlighting, and rendering agree.

use unicode_segmentation::UnicodeSegmentation;

use super::text::{TextBuffer, display_width, grapheme_width, single_cell_ascii};

/// A visual line identified by its logical line and display-column range.
#[derive(Clone, Copy)]
pub(crate) struct VisualRow {
    pub(crate) line: usize,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) byte_start: usize,
    pub(crate) continues: bool,
}

impl VisualRow {
    /// Converts a display offset to a column inside this row.
    pub(crate) fn column(self, offset: usize) -> usize {
        self.start
            .saturating_add(offset)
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
        (line + count, column - start.map_or(0, |entry| entry.column))
    }

    pub(crate) fn is_wrapped(&self) -> bool {
        self.key.is_some_and(|(_, wrap)| wrap.is_some())
    }

    fn wrap_line(&mut self, line: usize, text: &str, width: usize) {
        if single_cell_ascii(text) {
            for start in (width..text.len()).step_by(width) {
                self.push_break(line, start, start);
            }
        } else {
            let mut start = 0;
            let mut end = 0;
            for (byte, grapheme) in text.grapheme_indices(true) {
                let cells = grapheme_width(grapheme, end);
                if end > start && end - start + cells > width {
                    start = end;
                    self.push_break(line, start, byte);
                }
                end += cells;
            }
        }
    }

    fn push_break(&mut self, line: usize, column: usize, byte: usize) {
        self.breaks.push(WrapBreak {
            row: line + self.breaks.len() + 1,
            line,
            column,
            byte,
        });
    }
}
