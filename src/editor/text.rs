//! Edits UTF-8 text at grapheme boundaries and maps it to terminal cells.
//!
//! The cursor is a byte offset into the original text. Rendering and mouse
//! input use display columns instead: tabs and wide graphemes can occupy
//! multiple terminal cells. Both directions use the same width calculation.

use std::{borrow::Cow, ops::Range};

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};
use unicode_width::UnicodeWidthStr;

const TAB_WIDTH: usize = 4;

/// Navigation units shared by the editor and single-line input.
pub(crate) enum Movement {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    DocumentStart,
    DocumentEnd,
    Rows(isize),
    ParagraphUp,
    ParagraphDown,
}

/// Stores text, an insertion point, and an optional selection anchor.
pub(crate) struct TextBuffer {
    text: String,
    cursor_byte: usize,
    anchor_byte: Option<usize>,
    preferred_column: Option<usize>,
    newline: &'static str,
    edited: bool,
    changed_from: Option<usize>,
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
            anchor_byte: None,
            preferred_column: None,
            newline,
            edited: false,
            changed_from: Some(0),
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }

    /// Returns the selected bytes in document order, regardless of direction.
    pub(crate) fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor_byte?;
        (anchor != self.cursor_byte)
            .then(|| anchor.min(self.cursor_byte)..anchor.max(self.cursor_byte))
    }

    pub(crate) fn selected_text(&self) -> Option<&str> {
        self.selection().map(|range| &self.text[range])
    }

    pub(crate) fn select_all(&mut self) {
        self.anchor_byte = Some(0);
        self.cursor_byte = self.text.len();
        self.preferred_column = None;
    }

    pub(crate) fn clear_selection(&mut self) {
        self.anchor_byte = None;
    }

    /// Reports whether the text may have changed since it was marked saved.
    pub(crate) fn was_edited(&self) -> bool {
        self.edited
    }

    pub(crate) fn mark_saved(&mut self) {
        self.edited = false;
    }

    /// Takes the earliest byte that might have changed since the last render.
    pub(crate) fn take_change(&mut self) -> Option<usize> {
        self.changed_from.take()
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
    pub(crate) fn move_to(&mut self, row: usize, column: usize, extend: bool) {
        self.update_selection(extend);
        self.cursor_byte = self.byte_at(row, column);
        self.preferred_column = None;
    }

    /// Applies navigation from the caret, keeping the original anchor with Shift.
    ///
    /// Unmodified horizontal arrows collapse a selection to its corresponding
    /// edge. Vertical movement retains the intended display column across short lines.
    pub(crate) fn navigate(&mut self, movement: Movement, extend: bool) {
        use Movement::*;

        let collapsed = self
            .selection()
            .filter(|_| !extend)
            .and_then(|range| match movement {
                Left => Some(range.start),
                Right => Some(range.end),
                _ => None,
            });
        self.update_selection(extend);
        if let Some(edge) = collapsed {
            self.cursor_byte = edge;
            self.preferred_column = None;
            return;
        }
        if let Rows(rows) = movement {
            let (row, column) = self.position();
            let target = row.saturating_add_signed(rows).min(self.line_count() - 1);
            let column = *self.preferred_column.get_or_insert(column);
            self.cursor_byte = self.byte_at(target, column);
            return;
        }
        self.cursor_byte = match movement {
            Left => self.previous_boundary().unwrap_or(self.cursor_byte),
            Right => self.next_boundary().unwrap_or(self.cursor_byte),
            WordLeft => {
                self.cursor_byte
                    - word_distance(self.text[..self.cursor_byte].graphemes(true).rev())
            }
            WordRight => {
                self.cursor_byte + word_distance(self.text[self.cursor_byte..].graphemes(true))
            }
            LineStart => self.line_start(),
            LineEnd => self.line_end(),
            DocumentStart => 0,
            DocumentEnd => self.text.len(),
            ParagraphUp => self.paragraph_boundary(false),
            ParagraphDown => self.paragraph_boundary(true),
            Rows(_) => self.cursor_byte,
        };
        self.preferred_column = None;
    }

    fn update_selection(&mut self, extend: bool) {
        if extend {
            self.anchor_byte.get_or_insert(self.cursor_byte);
        } else {
            self.clear_selection();
        }
    }

    fn byte_at(&self, row: usize, column: usize) -> usize {
        self.lines()
            .nth(row)
            .map_or(self.text.len(), |(start, line)| {
                let mut cell = 0;
                for (index, grapheme) in line.grapheme_indices(true) {
                    cell += grapheme_width(grapheme, cell);
                    if cell > column {
                        return start + index;
                    }
                }
                start + line.len()
            })
    }

    fn line_start(&self) -> usize {
        self.text[..self.cursor_byte]
            .rfind('\n')
            .map_or(0, |index| index + 1)
    }

    fn line_end(&self) -> usize {
        let tail = &self.text[self.cursor_byte..];
        self.cursor_byte
            + tail.find('\n').map_or(tail.len(), |index| {
                tail[..index]
                    .strip_suffix('\r')
                    .unwrap_or(&tail[..index])
                    .len()
            })
    }

    /// Finds paragraph starts separated by blank lines, without allocating.
    fn paragraph_boundary(&self, forward: bool) -> usize {
        let start = self.line_start();
        if forward {
            let mut blank_seen = false;
            let mut offset = start;
            for line in self.text[start..].split_inclusive('\n') {
                if line.trim().is_empty() {
                    blank_seen = true;
                } else if blank_seen {
                    return offset;
                }
                offset += line.len();
            }
            return self.text.len();
        }
        let mut offset = start;
        let mut found_text =
            self.cursor_byte > start && !self.text[start..self.line_end()].trim().is_empty();
        for line in self.text[..start].split_inclusive('\n').rev() {
            if line.trim().is_empty() && found_text {
                return offset;
            }
            found_text |= !line.trim().is_empty();
            offset -= line.len();
        }
        0
    }

    /// Inserts ordinary text; callers route Enter and pasted newlines separately.
    pub(crate) fn insert(&mut self, text: &str) {
        if !text.is_empty() {
            self.replace(
                self.selection()
                    .unwrap_or(self.cursor_byte..self.cursor_byte),
                text,
            );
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

    /// Inserts only the first line in fields that cannot accept line breaks.
    pub(crate) fn paste_single_line(&mut self, text: &str) {
        let line = text.split(['\r', '\n']).next().unwrap_or_default();
        let insertion: String = line
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        self.insert(&insertion);
    }

    pub(crate) fn backspace(&mut self) {
        if !self.delete_selection()
            && let Some(start) = self.previous_boundary()
        {
            self.replace(start..self.cursor_byte, "");
        }
    }

    pub(crate) fn delete(&mut self) {
        if !self.delete_selection()
            && let Some(end) = self.next_boundary()
        {
            self.replace(self.cursor_byte..end, "");
        }
    }

    /// Deletes the current selection and reports whether any text was removed.
    pub(crate) fn delete_selection(&mut self) -> bool {
        if let Some(range) = self.selection() {
            self.replace(range, "");
            true
        } else {
            false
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
    fn replace(&mut self, range: Range<usize>, replacement: &str) {
        // An edit at a line boundary can join a neighboring CR and LF.
        let affected = range.start.saturating_sub(1);
        self.changed_from = Some(
            self.changed_from
                .map_or(affected, |previous| previous.min(affected)),
        );
        self.cursor_byte = range.start + replacement.len();
        self.text.replace_range(range, replacement);
        let mut cursor = GraphemeCursor::new(self.cursor_byte, self.text.len(), true);
        if !matches!(cursor.is_boundary(&self.text, 0), Ok(true)) {
            self.cursor_byte = self.next_boundary().unwrap_or(self.text.len());
        }
        self.preferred_column = None;
        self.clear_selection();
        self.edited = true;
    }
}

/// Skips whitespace followed by a word or a run of punctuation.
///
/// Underscores are part of identifiers; measuring whole graphemes keeps
/// combining characters and emoji intact in both directions.
fn word_distance<'a>(graphemes: impl Iterator<Item = &'a str>) -> usize {
    let mut bytes = 0;
    let mut word = None;
    for grapheme in graphemes {
        let first = grapheme.chars().next().unwrap_or(' ');
        let is_word = first.is_alphanumeric() || first == '_';
        if let Some(word) = word {
            if first.is_whitespace() || word != is_word {
                break;
            }
        } else if !first.is_whitespace() {
            word = Some(is_word);
        }
        bytes += grapheme.len();
    }
    bytes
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
    visible_graphemes(text, left, width)
        .map(|(_, symbol)| symbol)
        .collect()
}

/// Yields renderable graphemes with their original byte offsets for styling.
pub(crate) fn visible_graphemes(
    text: &str,
    left: usize,
    width: usize,
) -> impl Iterator<Item = (usize, Cow<'_, str>)> {
    let right = left.saturating_add(width);
    text.grapheme_indices(true)
        .scan(0, move |column, (offset, grapheme)| {
            if *column >= right || width == 0 {
                return None;
            }
            let start = *column;
            let cells = grapheme_width(grapheme, start);
            *column += cells;
            let visible = (*column).min(right).saturating_sub(start.max(left));
            Some((offset, grapheme, cells, visible))
        })
        .filter(|&(_, _, _, visible)| visible > 0)
        .map(|(offset, grapheme, cells, visible)| {
            let symbol = if visible < cells || grapheme == "\t" {
                Cow::Owned(" ".repeat(visible))
            } else {
                Cow::Borrowed(safe_grapheme(grapheme))
            };
            (offset, symbol)
        })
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
    use super::{Movement, TextBuffer, clip_line};

    #[test]
    fn deletes_combining_characters_and_crlf_as_units() {
        let mut buffer = TextBuffer::new(String::from("e\u{301}\r\nnext"));
        buffer.move_to(1, 0, false);
        buffer.backspace();
        assert_eq!(buffer.as_str(), "e\u{301}next");
        buffer.backspace();
        assert_eq!(buffer.as_str(), "next");
    }

    #[test]
    fn display_columns_match_tabs_and_wide_graphemes() {
        let mut buffer = TextBuffer::new(String::from("\t雪x"));
        buffer.move_to(0, 5, false);
        assert_eq!(buffer.position(), (0, 4));
        buffer.navigate(Movement::Right, false);
        assert_eq!(buffer.position(), (0, 6));
        assert_eq!(clip_line(buffer.as_str(), 5, 2), " x");
        assert_eq!(clip_line("a\x1b", 0, 2), "a�");
    }

    #[test]
    fn extends_selection_backwards_and_replaces_whole_graphemes() {
        let mut buffer = TextBuffer::new(String::from("café_no e\u{301}\r\nlast"));
        buffer.navigate(Movement::LineEnd, false);
        buffer.navigate(Movement::WordLeft, true);
        assert_eq!(buffer.selected_text(), Some("e\u{301}"));
        buffer.navigate(Movement::WordLeft, true);
        assert_eq!(buffer.selected_text(), Some("café_no e\u{301}"));
        buffer.insert("雪");
        assert_eq!(buffer.as_str(), "雪\r\nlast");
        assert!(buffer.selection().is_none());
    }

    #[test]
    fn selects_between_paragraphs_and_collapses_toward_the_arrow() {
        let mut buffer = TextBuffer::new(String::from("first\r\nsecond\r\n\r\nthird\r\n"));
        buffer.navigate(Movement::ParagraphDown, true);
        assert_eq!(buffer.selected_text(), Some("first\r\nsecond\r\n\r\n"));
        buffer.navigate(Movement::Left, false);
        assert_eq!(buffer.position(), (0, 0));
        buffer.move_to(3, 2, false);
        buffer.navigate(Movement::ParagraphUp, true);
        assert_eq!(buffer.selected_text(), Some("th"));
        buffer.navigate(Movement::ParagraphUp, true);
        assert_eq!(buffer.selected_text(), Some("first\r\nsecond\r\n\r\nth"));
    }
}
