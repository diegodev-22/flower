//! Maps display rows to logical lines without modifying document bytes.
//!
//! Wrap boundaries preserve graphemes and use the original logical tab stops,
//! so cursor movement, mouse input, highlighting, and rendering agree. Wrapped
//! continuations can add visual padding to match the logical line's indentation.
//! A viewport belongs to one editor view; another view of the same buffer
//! can have different measurements without invalidating this cache.

use unicode_segmentation::UnicodeSegmentation;

use super::text::{LineEdit, TextBuffer, display_width, grapheme_width, single_cell_ascii};

/// A visual line identified by its logical line and display-column range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VisualRow {
    pub(crate) line: usize,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) byte_start: usize,
    /// Byte offset of the next continuation, or the logical line's end.
    pub(crate) byte_end: Option<usize>,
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
    widths: Vec<usize>,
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
    /// Updates the row map for the current buffer revision and wrap width.
    ///
    /// `wrap` is measured in terminal cells; `None` measures unwrapped
    /// widths instead. The incremental path is available only when the width
    /// is unchanged and the buffer still has the preceding revision's edit.
    pub(crate) fn update(&mut self, buffer: &TextBuffer, wrap: Option<usize>) {
        let key = (buffer.revision(), wrap);
        if self.key == Some(key) {
            return;
        }
        let edit = self.key.and_then(|(revision, previous_wrap)| {
            if previous_wrap == wrap {
                buffer.edit_since(revision)
            } else {
                None
            }
        });
        self.key = Some(key);
        if let Some(edit) = edit {
            if let Some(width) = wrap {
                self.update_breaks(buffer, edit, width.max(1));
            } else {
                self.update_widths(buffer, edit);
            }
        } else {
            self.breaks.clear();
            self.widths.clear();
            self.content_width = 0;
            for (line, (_, text)) in buffer.lines().enumerate() {
                if let Some(width) = wrap {
                    wrap_line(line, text, width.max(1), 0, &mut self.breaks);
                } else {
                    let width = display_width(text) + 1;
                    self.widths.push(width);
                    self.content_width = self.content_width.max(width);
                }
            }
        }
        self.row_count = buffer.line_count() + self.breaks.len();
    }

    fn update_breaks(&mut self, buffer: &TextBuffer, edit: &LineEdit, width: usize) {
        let start = self.breaks.partition_point(|entry| entry.line < edit.first);
        let end = self
            .breaks
            .partition_point(|entry| entry.line <= edit.old_last);
        let mut replacement = Vec::new();
        for (offset, (_, text)) in buffer
            .lines_from(edit.first)
            .take(edit.new_last - edit.first + 1)
            .enumerate()
        {
            wrap_line(edit.first + offset, text, width, start, &mut replacement);
        }
        let new_end = start + replacement.len();
        let line_delta = edit.new_last as isize - edit.old_last as isize;
        let row_delta = line_delta + new_end as isize - end as isize;
        self.breaks.splice(start..end, replacement);
        if line_delta != 0 || row_delta != 0 {
            for entry in &mut self.breaks[new_end..] {
                entry.line = entry.line.saturating_add_signed(line_delta);
                entry.row = entry.row.saturating_add_signed(row_delta);
            }
        }
    }

    fn update_widths(&mut self, buffer: &TextBuffer, edit: &LineEdit) {
        let old = edit.first..=edit.old_last;
        let removed_max = self.widths[old.clone()].contains(&self.content_width);
        let mut new_max = 0;
        let widths = buffer
            .lines_from(edit.first)
            .take(edit.new_last - edit.first + 1)
            .map(|(_, text)| {
                let width = display_width(text) + 1;
                new_max = new_max.max(width);
                width
            });
        drop(self.widths.splice(old, widths));
        self.content_width = if removed_max && new_max < self.content_width {
            self.widths.iter().copied().max().unwrap_or(0)
        } else {
            self.content_width.max(new_max)
        };
    }

    /// Maps a zero-based visual row to its logical line and wrap boundaries.
    ///
    /// A row without a following wrap break has no explicit end byte; the
    /// caller can use the logical line's end from the buffer.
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
            byte_end: end.map(|entry| entry.byte),
            indent: start.map_or(0, |entry| entry.indent),
            end: end.map_or(usize::MAX, |entry| entry.column),
            continues: end.is_some(),
        }
    }

    /// Returns the document byte offset of the first cell of a visual row.
    pub(crate) fn row_byte(&self, buffer: &TextBuffer, row: usize) -> usize {
        let visual = self.row(row);
        let (start, _) = buffer.line(visual.line);
        start + visual.byte_start
    }

    /// Finds the visual row containing a document byte, including wrap continuations.
    pub(crate) fn row_at_byte(&self, buffer: &TextBuffer, byte: usize) -> usize {
        let line = buffer.row_at(byte);
        let (start, _) = buffer.line(line);
        let breaks = self
            .breaks
            .partition_point(|entry| (entry.line, entry.byte) <= (line, byte - start));
        line + breaks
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
}

/// Appends the line's wrap breaks after `prefix` previously measured breaks.
fn wrap_line(line: usize, text: &str, width: usize, prefix: usize, breaks: &mut Vec<WrapBreak>) {
    let mut push_break = |column, byte, indent| {
        breaks.push(WrapBreak {
            row: line + prefix + breaks.len() + 1,
            line,
            column,
            byte,
            indent,
        });
    };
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
            push_break(start, start, indent);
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
                push_break(start, byte, row_indent);
            }
            end += cells;
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/editor/viewport.rs"]
mod tests;
