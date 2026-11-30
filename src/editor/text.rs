//! Edits UTF-8 text at grapheme boundaries and maps it to terminal cells.
//!
//! The cursor is a byte offset into the original text. Rendering and mouse
//! input use display columns instead: tabs and wide graphemes can occupy
//! multiple terminal cells. Both directions use the same width calculation.

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};
use unicode_width::UnicodeWidthStr;

const TAB_WIDTH: usize = 4;

/// Stores text and an insertion point without depending on terminal APIs.
pub(crate) struct TextBuffer {
    text: String,
    cursor_byte: usize,
    preferred_column: Option<usize>,
    newline: &'static str,
    edited: bool,
}

impl TextBuffer {
    /// Opens with the cursor at the start and chooses an insertion line ending.
    pub(crate) fn new(text: String) -> Self {
        let newline = match text.find('\n') {
            Some(index) if text[..index].ends_with('\r') => "\r\n",
            Some(_) => "\n",
            None if cfg!(windows) => "\r\n",
            None => "\n",
        };
        Self {
            text,
            cursor_byte: 0,
            preferred_column: None,
            newline,
            edited: false,
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }

    /// Reports whether the text may have changed since it was marked saved.
    pub(crate) fn was_edited(&self) -> bool {
        self.edited
    }

    pub(crate) fn mark_saved(&mut self) {
        self.edited = false;
    }

    /// Yields each line's starting byte and text without its line ending.
    ///
    /// A trailing newline contributes an empty final line so the cursor can
    /// move to the insertion point after it.
    pub(crate) fn lines(&self) -> impl Iterator<Item = (usize, &str)> {
        let mut offset = 0;
        self.text.split('\n').map(move |raw| {
            let start = offset;
            offset += raw.len() + 1;
            let line = if offset <= self.text.len() {
                raw.strip_suffix('\r').unwrap_or(raw)
            } else {
                raw
            };
            (start, line)
        })
    }

    pub(crate) fn line_count(&self) -> usize {
        self.text.bytes().filter(|&byte| byte == b'\n').count() + 1
    }

    /// Returns the cursor's zero-based row and terminal display column.
    pub(crate) fn position(&self) -> (usize, usize) {
        let prefix = &self.text[..self.cursor_byte];
        let row = prefix.bytes().filter(|&byte| byte == b'\n').count();
        let line_prefix = prefix.rsplit('\n').next().unwrap_or_default();
        (row, display_width(line_prefix))
    }

    /// Moves to a display column, snapping inside wide cells to their start.
    pub(crate) fn move_to(&mut self, row: usize, column: usize) {
        let target = self.lines().nth(row).map(|(start, line)| {
            let mut cell = 0;
            for (index, grapheme) in line.grapheme_indices(true) {
                cell += grapheme_width(grapheme, cell);
                if cell > column {
                    return start + index;
                }
            }
            start + line.len()
        });
        self.cursor_byte = target.unwrap_or(self.text.len());
        self.preferred_column = None;
    }

    /// Preserves the desired column when moving through shorter lines.
    pub(crate) fn move_vertical(&mut self, rows: isize) {
        let (row, column) = self.position();
        let target = row.saturating_add_signed(rows).min(self.line_count() - 1);
        let preferred_column = self.preferred_column.unwrap_or(column);
        self.move_to(target, preferred_column);
        self.preferred_column = Some(preferred_column);
    }

    pub(crate) fn move_start(&mut self) {
        self.cursor_byte = self.text[..self.cursor_byte]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        self.preferred_column = None;
    }

    pub(crate) fn move_end(&mut self) {
        let tail = &self.text[self.cursor_byte..];
        self.cursor_byte += tail.find('\n').map_or(tail.len(), |index| {
            tail[..index]
                .strip_suffix('\r')
                .unwrap_or(&tail[..index])
                .len()
        });
        self.preferred_column = None;
    }

    pub(crate) fn move_left(&mut self) {
        self.cursor_byte = self.previous_boundary().unwrap_or(self.cursor_byte);
        self.preferred_column = None;
    }

    pub(crate) fn move_right(&mut self) {
        self.cursor_byte = self.next_boundary().unwrap_or(self.cursor_byte);
        self.preferred_column = None;
    }

    /// Inserts ordinary text; callers route Enter and pasted newlines separately.
    pub(crate) fn insert(&mut self, text: &str) {
        if !text.is_empty() {
            self.replace(self.cursor_byte, self.cursor_byte, text);
        }
    }

    pub(crate) fn insert_newline(&mut self) {
        self.insert(self.newline);
    }

    /// Adapts pasted line endings to the document and strips unsupported controls.
    pub(crate) fn paste(&mut self, text: &str) {
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut insertion = String::new();
        for character in normalized.chars() {
            match character {
                '\n' => insertion.push_str(self.newline),
                '\t' => insertion.push(character),
                character if !character.is_control() => insertion.push(character),
                _ => {}
            }
        }
        self.insert(&insertion);
    }

    pub(crate) fn backspace(&mut self) {
        if let Some(start) = self.previous_boundary() {
            self.replace(start, self.cursor_byte, "");
        }
    }

    pub(crate) fn delete(&mut self) {
        if let Some(end) = self.next_boundary() {
            self.replace(self.cursor_byte, end, "");
        }
    }

    fn previous_boundary(&self) -> Option<usize> {
        GraphemeCursor::new(self.cursor_byte, self.text.len(), true)
            .prev_boundary(&self.text, 0)
            .ok()
            .flatten()
    }

    fn next_boundary(&self) -> Option<usize> {
        GraphemeCursor::new(self.cursor_byte, self.text.len(), true)
            .next_boundary(&self.text, 0)
            .ok()
            .flatten()
    }

    /// Repairs the insertion point if the edit fused neighboring graphemes.
    fn replace(&mut self, start: usize, end: usize, replacement: &str) {
        self.text.replace_range(start..end, replacement);
        self.cursor_byte = start + replacement.len();
        let mut cursor = GraphemeCursor::new(self.cursor_byte, self.text.len(), true);
        if !matches!(cursor.is_boundary(&self.text, 0), Ok(true)) {
            self.cursor_byte = self.next_boundary().unwrap_or(self.text.len());
        }
        self.preferred_column = None;
        self.edited = true;
    }
}

/// Measures a line using the same tab and control-character rules as rendering.
pub(crate) fn display_width(text: &str) -> usize {
    text.graphemes(true).fold(0, |column, grapheme| {
        column + grapheme_width(grapheme, column)
    })
}

/// Crops a display line without emitting terminal control characters.
///
/// A partially visible wide grapheme is replaced by spaces to preserve cell
/// alignment. Tabs are expanded based on their original column.
pub(crate) fn clip_line(text: &str, left: usize, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let right = left.saturating_add(width);
    let mut output = String::new();
    let mut column = 0;
    for grapheme in text.graphemes(true) {
        let cells = grapheme_width(grapheme, column);
        let next = column + cells;
        if column >= right {
            break;
        }
        if cells > 0 && next > left {
            let visible = next.min(right) - column.max(left);
            if visible < cells || grapheme == "\t" {
                output.extend(std::iter::repeat_n(' ', visible));
            } else {
                output.push_str(safe_grapheme(grapheme));
            }
        }
        column = next;
    }
    output
}

fn grapheme_width(grapheme: &str, column: usize) -> usize {
    if grapheme == "\t" {
        TAB_WIDTH - column % TAB_WIDTH
    } else {
        UnicodeWidthStr::width(safe_grapheme(grapheme))
    }
}

fn safe_grapheme(grapheme: &str) -> &str {
    if grapheme.chars().any(char::is_control) {
        "�"
    } else {
        grapheme
    }
}

#[cfg(test)]
mod tests {
    use super::{TextBuffer, clip_line};

    #[test]
    fn deletes_combining_characters_and_crlf_as_units() {
        let mut buffer = TextBuffer::new(String::from("e\u{301}\r\nnext"));
        buffer.move_to(1, 0);
        buffer.backspace();
        assert_eq!(buffer.as_str(), "e\u{301}next");
        buffer.backspace();
        assert_eq!(buffer.as_str(), "next");
    }

    #[test]
    fn display_columns_match_tabs_and_wide_graphemes() {
        let mut buffer = TextBuffer::new(String::from("\t雪x"));
        buffer.move_to(0, 5);
        assert_eq!(buffer.position(), (0, 4));
        buffer.move_right();
        assert_eq!(buffer.position(), (0, 6));
        assert_eq!(clip_line(buffer.as_str(), 5, 2), " x");
        assert_eq!(clip_line("a\x1b", 0, 2), "a�");
    }
}
