//! Edits UTF-8 text at grapheme boundaries and maps it to terminal cells.
//!
//! The cursor is a byte offset into the original text. Rendering and mouse
//! input use display columns instead: tabs and wide graphemes can occupy
//! multiple terminal cells. Both directions use the same width calculation.
//! Logical line starts and edit revisions let syntax and layout consumers
//! update their caches independently of undo and redo.

use std::{borrow::Cow, ops::Range};

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};
use unicode_width::UnicodeWidthStr;

use super::history::{Edit, History};

const TAB_WIDTH: usize = 4;

/// Selects the local rules for indenting a new document line.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Indentation {
    Plain,
    Braces,
    Python,
}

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
    line_starts: Vec<usize>,
    history: History,
    cursor_byte: usize,
    anchor_byte: Option<usize>,
    preferred_column: Option<usize>,
    overwrite_mode: bool,
    newline: &'static str,
    edited: bool,
    changed_from: Option<usize>,
    revision: usize,
    last_edit: Option<LineEdit>,
}

/// The inclusive old and new line ranges touched by the latest revision.
pub(super) struct LineEdit {
    pub(super) first: usize,
    pub(super) old_last: usize,
    pub(super) new_last: usize,
}

impl TextBuffer {
    /// Opens with the cursor at the start and chooses an insertion line ending.
    ///
    /// The first newline determines the convention; a file without newlines
    /// uses the platform default. Existing bytes are preserved either way.
    pub(crate) fn new(text: String) -> Self {
        let newline = match text.find('\n') {
            Some(index) if text[..index].ends_with('\r') => "\r\n",
            Some(_) => "\n",
            None if cfg!(windows) => "\r\n",
            None => "\n",
        };
        let line_starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(byte, _)| byte + 1))
            .collect();
        Self {
            text,
            line_starts,
            history: History::default(),
            cursor_byte: 0,
            anchor_byte: None,
            preferred_column: None,
            overwrite_mode: false,
            newline,
            edited: false,
            changed_from: Some(0),
            revision: 0,
            last_edit: None,
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }

    /// Returns the caret offset in document bytes.
    pub(crate) fn cursor_byte(&self) -> usize {
        self.cursor_byte
    }

    /// Returns the document's line ending for newly inserted text.
    pub(crate) fn line_ending(&self) -> &'static str {
        self.newline
    }

    /// Reports whether typed characters replace the next grapheme.
    pub(crate) fn overwrite_mode(&self) -> bool {
        self.overwrite_mode
    }

    /// Toggles overtype mode without merging edits across the mode change.
    pub(crate) fn toggle_overwrite_mode(&mut self) {
        self.history.break_typing();
        self.overwrite_mode = !self.overwrite_mode;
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
        self.history.break_typing();
        self.anchor_byte = Some(0);
        self.cursor_byte = self.text.len();
        self.preferred_column = None;
    }

    pub(crate) fn clear_selection(&mut self) {
        self.history.break_typing();
        self.anchor_byte = None;
    }

    /// Ends the current typing step when leaving or reactivating the buffer.
    pub(crate) fn break_typing(&mut self) {
        self.history.break_typing();
    }

    /// Reports whether the text may have changed since it was marked saved.
    pub(crate) fn was_edited(&self) -> bool {
        self.edited
    }

    pub(crate) fn mark_saved(&mut self) {
        self.history.break_typing();
        self.edited = false;
    }

    /// Reports the earliest byte offset of a line that needs rehighlighting.
    ///
    /// Successive edits retain the earliest affected line until syntax colors
    /// for the current revision have been published.
    pub(crate) fn change_start(&self) -> Option<usize> {
        self.changed_from
    }

    /// Marks the current revision's colors as published.
    pub(crate) fn clear_change(&mut self) {
        self.changed_from = None;
    }

    /// Identifies edits independently of consumers of [`Self::clear_change`].
    pub(crate) fn revision(&self) -> usize {
        self.revision
    }

    /// Returns the affected rows if the reader is exactly one edit behind.
    pub(super) fn edit_since(&self, revision: usize) -> Option<&LineEdit> {
        self.last_edit
            .as_ref()
            .filter(|_| revision.wrapping_add(1) == self.revision)
    }

    /// Yields each line's starting byte and text without its line ending.
    ///
    /// A trailing newline contributes an empty final line so the cursor can
    /// move to the insertion point after it.
    pub(crate) fn lines(&self) -> impl Iterator<Item = (usize, &str)> {
        self.lines_from(0)
    }

    /// Starts iteration at a logical row without scanning the preceding text.
    pub(crate) fn lines_from(&self, row: usize) -> impl Iterator<Item = (usize, &str)> {
        (row..self.line_count()).map(|row| self.line(row))
    }

    /// Estimates the indentation step from the start of a newly loaded document.
    ///
    /// Only changes by a full two- or four-space level provide evidence. The
    /// extra column in a block comment or an aligned continuation is not a level.
    pub(super) fn detect_indent_width(&self) -> usize {
        let mut two_space_steps = 0;
        let mut four_space_steps = 0;
        let mut previous = 0;
        for (_, line) in self.lines().take(128) {
            let indent = leading_indent(line);
            let content = &line[indent.len()..];
            if content.is_empty() || content.starts_with('*') {
                continue;
            }
            let columns = display_width(indent);
            if !indent.contains('\t') {
                match columns.saturating_sub(previous) {
                    2 => two_space_steps += 1,
                    4 => four_space_steps += 1,
                    _ => {}
                }
            }
            previous = columns;
        }
        if two_space_steps > four_space_steps {
            2
        } else {
            TAB_WIDTH
        }
    }

    pub(super) fn line(&self, row: usize) -> (usize, &str) {
        let start = self.line_starts[row];
        let line = if let Some(next) = self.line_starts.get(row + 1) {
            let raw = &self.text[start..next - 1];
            raw.strip_suffix('\r').unwrap_or(raw)
        } else {
            &self.text[start..]
        };
        (start, line)
    }

    /// Returns the logical row containing the given document byte offset.
    pub(super) fn row_at(&self, byte: usize) -> usize {
        self.line_starts.partition_point(|&start| start <= byte) - 1
    }

    pub(crate) fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Returns the cursor's zero-based row and terminal display column.
    pub(crate) fn position(&self) -> (usize, usize) {
        let row = self.row_at(self.cursor_byte);
        (
            row,
            display_width(&self.text[self.line_starts[row]..self.cursor_byte]),
        )
    }

    /// Moves to a display column, snapping inside wide cells to their start.
    ///
    /// `row` is a zero-based logical line, and `column` is measured in cells
    /// from its start. `extend` preserves or creates the selection anchor.
    pub(crate) fn move_to(&mut self, row: usize, column: usize, extend: bool) {
        self.update_selection(extend);
        self.cursor_byte = self.byte_at(row, column);
        self.preferred_column = None;
    }

    /// Selects line-relative byte offsets, including any graphemes they overlap.
    pub(crate) fn select_line_bytes(&mut self, row: usize, bytes: Range<usize>) {
        let (start, line) = self.line(row.min(self.line_count() - 1));
        self.select_bytes(start + bytes.start.min(line.len())..start + bytes.end.min(line.len()));
    }

    /// Selects document byte offsets, expanding the range to include overlapping graphemes.
    pub(crate) fn select_bytes(&mut self, bytes: Range<usize>) {
        let boundary = |offset: usize, forward| {
            let text = self.as_str();
            let byte = text.floor_char_boundary(offset.min(text.len()));
            let mut cursor = GraphemeCursor::new(byte, text.len(), true);
            if cursor.is_boundary(text, 0) == Ok(true) {
                byte
            } else if forward {
                cursor
                    .next_boundary(text, 0)
                    .ok()
                    .flatten()
                    .unwrap_or(text.len())
            } else {
                cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0)
            }
        };
        let anchor = (!bytes.is_empty()).then(|| boundary(bytes.start, false));
        self.cursor_byte = boundary(bytes.end, !bytes.is_empty());
        self.anchor_byte = anchor;
        self.history.break_typing();
        self.preferred_column = None;
    }

    /// Keeps the desired column across visual rows with different lengths.
    pub(crate) fn visual_column(&self, current: usize) -> usize {
        self.preferred_column.unwrap_or(current)
    }

    /// Moves to the logical position resolved by the viewport for a visual row.
    ///
    /// `preferred` is the desired visual column before clamping on a short
    /// row; keeping it lets later vertical moves recover that column.
    pub(crate) fn move_to_visual_row(
        &mut self,
        row: usize,
        column: usize,
        preferred: usize,
        extend: bool,
    ) {
        self.move_to(row, column, extend);
        self.preferred_column = Some(preferred);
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
            WordLeft => self.word_boundary(false),
            WordRight => self.word_boundary(true),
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
        self.history.break_typing();
        if extend {
            self.anchor_byte.get_or_insert(self.cursor_byte);
        } else {
            self.clear_selection();
        }
    }

    fn byte_at(&self, row: usize, column: usize) -> usize {
        self.lines_from(row)
            .next()
            .map_or(self.text.len(), |(start, line)| {
                if single_cell_ascii(line) {
                    return start + column.min(line.len());
                }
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
        self.line_starts[self.row_at(self.cursor_byte)]
    }

    fn word_boundary(&self, forward: bool) -> usize {
        if forward {
            self.cursor_byte + word_distance(self.text[self.cursor_byte..].graphemes(true))
        } else {
            self.cursor_byte - word_distance(self.text[..self.cursor_byte].graphemes(true).rev())
        }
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
        self.insert_text(text, false);
    }

    /// Inserts one typed character, allowing a burst to be undone together.
    pub(crate) fn type_character(&mut self, character: char) {
        self.insert_text(character.encode_utf8(&mut [0; 4]), true);
    }

    /// Inserts a source character, optionally pairing and skipping matching delimiters.
    ///
    /// Closing braces still outdent according to the active language when pairing is off.
    pub(crate) fn type_code_character(
        &mut self,
        character: char,
        indentation: Indentation,
        auto_close: bool,
    ) {
        if auto_close
            && self.selection().is_none()
            && is_closing_delimiter(character)
            && self.text[self.cursor_byte..].starts_with(character)
        {
            self.navigate(Movement::Right, false);
            return;
        }

        if character == '}' && indentation == Indentation::Braces && self.outdent_closing_brace() {
            return;
        }

        if auto_close
            && let Some(closing) = opening_delimiter(character)
            && !(matches!(character, '\'' | '"' | '`') && self.is_escaped(self.cursor_byte))
        {
            let range = self
                .selection()
                .unwrap_or(self.cursor_byte..self.cursor_byte);
            let selected = self.text[range.clone()].to_owned();
            let mut replacement = String::with_capacity(selected.len() + 2);
            replacement.push(character);
            replacement.push_str(&selected);
            replacement.push(closing);
            let inner_start = range.start + character.len_utf8();
            let caret = inner_start + selected.len();
            let anchor = (!selected.is_empty()).then_some(inner_start);
            self.history.break_typing();
            self.replace_with_selection(range, &replacement, caret, anchor, true);
            return;
        }

        self.type_character(character);
    }

    /// Removes an empty automatically paired delimiter with one Backspace.
    pub(crate) fn backspace_code(&mut self) {
        if self.selection().is_none()
            && let (Some(previous), Some(next)) = (
                self.text[..self.cursor_byte].chars().next_back(),
                self.text[self.cursor_byte..].chars().next(),
            )
            && matching_delimiters(previous, next)
        {
            let start = self.cursor_byte - previous.len_utf8();
            let end = self.cursor_byte + next.len_utf8();
            self.replace(start..end, "", false);
            return;
        }

        self.backspace();
    }

    fn is_escaped(&self, byte: usize) -> bool {
        self.text[..byte]
            .chars()
            .rev()
            .take_while(|character| *character == '\\')
            .count()
            % 2
            == 1
    }

    fn outdent_closing_brace(&mut self) -> bool {
        let (start, line) = self.line(self.row_at(self.cursor_byte));
        let column = self.cursor_byte - start;
        let before = &line[..column.min(line.len())];
        if self.selection().is_none()
            && line.trim().is_empty()
            && let Some(outdented) = before.strip_suffix(code_indent(before))
        {
            self.replace(start + outdented.len()..self.cursor_byte, "}", false);
            true
        } else {
            false
        }
    }

    fn insert_text(&mut self, text: &str, typed: bool) {
        if !text.is_empty() {
            self.replace(
                self.selection().unwrap_or_else(|| {
                    let end = if typed && self.overwrite_mode {
                        self.next_boundary()
                            .filter(|&end| end <= self.line_end())
                            .unwrap_or(self.cursor_byte)
                    } else {
                        self.cursor_byte
                    };
                    self.cursor_byte..end
                }),
                text,
                typed,
            );
        }
    }

    /// Carries indentation onto a new line and adds a level after a block opener.
    pub(crate) fn insert_newline(&mut self, indentation: Indentation) {
        let mut range = self
            .selection()
            .unwrap_or(self.cursor_byte..self.cursor_byte);
        let (start, line) = self.line(self.row_at(range.start));
        let before = &line[..(range.start - start).min(line.len())];
        let indent = leading_indent(before);
        let mut insertion = format!("{}{indent}", self.newline);
        let code = before.trim_end();
        // Leave comment lines alone. This is a local typing aid, so it can
        // work even when an unfinished file cannot yet be parsed.
        let trimmed_code = code.trim_start();
        let opens_braces = indentation == Indentation::Braces
            && code.ends_with('{')
            && !code.contains("//")
            && !trimmed_code.starts_with("/*")
            && !trimmed_code.starts_with("* ");
        let opens_python_suite = indentation == Indentation::Python
            && code.ends_with(':')
            && matches!(
                trimmed_code
                    .split(|character: char| !character.is_ascii_alphabetic())
                    .next(),
                Some(
                    "if" | "elif"
                        | "else"
                        | "for"
                        | "while"
                        | "def"
                        | "class"
                        | "with"
                        | "try"
                        | "except"
                        | "finally"
                        | "async"
                        | "match"
                        | "case"
                )
            );
        if opens_braces || opens_python_suite {
            insertion.push_str(code_indent(indent));
        }
        let caret = range.start + insertion.len();
        let after = &self.text[range.end..];
        let trimmed = after.trim_start_matches([' ', '\t']);
        if opens_braces && range.is_empty() && trimmed.starts_with('}') {
            range.end += after.len() - trimmed.len();
            insertion.push_str(self.newline);
            insertion.push_str(indent);
        }
        self.replace_with_caret(range, &insertion, caret, false);
    }

    /// Uses four spaces in supported code unless the line already uses tabs.
    pub(crate) fn insert_indent(&mut self, indentation: Indentation) {
        let (_, line) = self.line(self.row_at(self.cursor_byte));
        let indent = if indentation != Indentation::Plain {
            code_indent(leading_indent(line))
        } else {
            "\t"
        };
        self.insert(indent);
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
            self.replace(start..self.cursor_byte, "", false);
        }
    }

    pub(crate) fn delete(&mut self) {
        if !self.delete_selection()
            && let Some(end) = self.next_boundary()
        {
            self.replace(self.cursor_byte..end, "", false);
        }
    }

    /// Deletes the selection or the next word boundary in the given direction.
    pub(crate) fn delete_word(&mut self, forward: bool) {
        if !self.delete_selection() {
            let boundary = self.word_boundary(forward);
            let cursor = self.cursor_byte;
            if boundary != cursor {
                self.replace(boundary.min(cursor)..boundary.max(cursor), "", false);
            }
        }
    }

    /// Deletes the current selection and reports whether any text was removed.
    pub(crate) fn delete_selection(&mut self) -> bool {
        if let Some(range) = self.selection() {
            self.replace(range, "", false);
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

    /// Replays an edit in either direction and restores its exact selection.
    pub(crate) fn history_step(&mut self, redo: bool) {
        // Keep the history separate while changing the text it refers to.
        let mut history = std::mem::take(&mut self.history);
        if let Some(edit) = history.step(redo) {
            let (old, new, selection) = if redo {
                (&edit.before, &edit.after, edit.after_selection)
            } else {
                (&edit.after, &edit.before, edit.before_selection)
            };
            self.replace_bytes(edit.start..edit.start + old.len(), new);
            (self.cursor_byte, self.anchor_byte) = selection;
            self.preferred_column = None;
        }
        self.history = history;
    }

    /// Records the edit and repairs the caret if neighboring graphemes fused.
    fn replace(&mut self, range: Range<usize>, replacement: &str, typed: bool) {
        let caret = range.start + replacement.len();
        self.replace_with_caret(range, replacement, caret, typed);
    }

    /// Applies a prepared byte replacement as one undo step.
    ///
    /// The range must be on UTF-8 boundaries and the caret must be a byte
    /// boundary within the replacement in the resulting document.
    pub(crate) fn replace_with_caret(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        caret: usize,
        typed: bool,
    ) {
        self.replace_with_selection(range, replacement, caret, None, typed);
    }

    /// Replaces a byte range and records both selections for undo and redo.
    ///
    /// `caret` and `anchor` are absolute byte offsets in the resulting
    /// document. The caller supplies a valid anchor within the replacement
    /// when selecting inserted text. The caret is advanced to a grapheme
    /// boundary if the replacement joins previously separate graphemes.
    pub(super) fn replace_with_selection(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        caret: usize,
        anchor: Option<usize>,
        typed: bool,
    ) {
        let before_selection = (self.cursor_byte, self.anchor_byte);
        let before = self.text[range.clone()].to_owned();
        let start = range.start;
        self.cursor_byte = caret;
        self.replace_bytes(range, replacement);
        let mut cursor = GraphemeCursor::new(self.cursor_byte, self.text.len(), true);
        if !matches!(cursor.is_boundary(&self.text, 0), Ok(true)) {
            self.cursor_byte = self.next_boundary().unwrap_or(self.text.len());
        }
        self.preferred_column = None;
        self.anchor_byte = anchor;
        self.history.record(
            Edit {
                start,
                before,
                after: replacement.to_owned(),
                before_selection,
                after_selection: (self.cursor_byte, anchor),
            },
            typed,
        );
    }

    /// Returns the logical line's leading spaces and tabs.
    pub(super) fn current_indent(&self) -> &str {
        let (_, line) = self.line(self.row_at(self.cursor_byte));
        leading_indent(line)
    }

    /// Applies a byte replacement and updates the logical line index.
    ///
    /// Only the affected line starts are rebuilt from text. Later lines keep
    /// their relative positions and shift by the change in byte length.
    fn replace_bytes(&mut self, range: Range<usize>, replacement: &str) {
        let first = self.row_at(range.start);
        let old_last = self.row_at(range.end);
        let delta = replacement.len() as isize - range.len() as isize;
        if delta != 0 {
            for start in &mut self.line_starts[old_last + 1..] {
                *start = start.saturating_add_signed(delta);
            }
        }
        let suffix_count = self.line_starts.len() - old_last - 1;
        self.line_starts.splice(
            first + 1..old_last + 1,
            replacement
                .match_indices('\n')
                .map(|(byte, _)| range.start + byte + 1),
        );
        let new_last = self.line_starts.len() - suffix_count - 1;
        self.last_edit = Some(LineEdit {
            first,
            old_last,
            new_last,
        });
        // Start at the logical line, including when an edit joins CR and LF.
        let affected = self.line_starts[first];
        self.changed_from = Some(
            self.changed_from
                .map_or(affected, |previous| previous.min(affected)),
        );
        self.text.replace_range(range, replacement);
        self.edited = true;
        self.revision = self.revision.wrapping_add(1);
    }
}

/// Returns the leading spaces and tabs without the rest of the line.
pub(crate) fn leading_indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

fn opening_delimiter(character: char) -> Option<char> {
    match character {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '`' => Some('`'),
        _ => None,
    }
}

fn is_closing_delimiter(character: char) -> bool {
    matches!(character, ')' | ']' | '}' | '"' | '\'' | '`')
}

fn matching_delimiters(opening: char, closing: char) -> bool {
    opening_delimiter(opening) == Some(closing)
}

pub(super) fn code_indent(indent: &str) -> &'static str {
    if indent.ends_with('\t') { "\t" } else { "    " }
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
    display_width_from(text, 0)
}

/// Measures a fragment using the tab stops of its original logical line.
pub(crate) fn display_width_from(text: &str, first_column: usize) -> usize {
    if single_cell_ascii(text) {
        return text.len();
    }
    text.graphemes(true).fold(first_column, |column, grapheme| {
        column + grapheme_width(grapheme, column)
    }) - first_column
}

/// Identifies lines whose byte offsets are also terminal cell offsets.
pub(crate) fn single_cell_ascii(text: &str) -> bool {
    text.bytes().all(|byte| (b' '..=b'~').contains(&byte))
}

/// Crops a display line without emitting terminal control characters.
///
/// A partially visible wide grapheme is replaced by spaces to preserve cell
/// alignment. Tabs are expanded based on their original column.
pub(crate) fn clip_line(text: &str, left: usize, width: usize) -> String {
    visible_graphemes(text, 0, left, width)
        .map(|(_, symbol)| symbol)
        .collect()
}

/// Yields renderable graphemes with byte offsets relative to the given fragment.
///
/// Column coordinates, including `left`, are relative to the logical line.
pub(crate) fn visible_graphemes(
    text: &str,
    first_column: usize,
    left: usize,
    width: usize,
) -> impl Iterator<Item = (usize, Cow<'_, str>)> {
    let right = left.saturating_add(width);
    text.grapheme_indices(true)
        .scan(first_column, move |column, (offset, grapheme)| {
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
                const SPACES: &str = "    ";
                SPACES
                    .get(..visible)
                    .map_or_else(|| Cow::Owned(" ".repeat(visible)), Cow::Borrowed)
            } else {
                Cow::Borrowed(safe_grapheme(grapheme))
            };
            (offset, symbol)
        })
}

pub(super) fn grapheme_width(grapheme: &str, column: usize) -> usize {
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
#[path = "../../tests/unit/editor/text.rs"]
mod tests;
