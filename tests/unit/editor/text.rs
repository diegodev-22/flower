//! Checks grapheme-aware editing, selection, and terminal cell alignment.
//!
//! Combining characters, line endings, tabs, and wide graphemes exercise
//! cases where byte offsets, editing units, and display columns differ.

use super::{Indentation, Movement, TextBuffer, clip_line};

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
fn overwrite_mode_replaces_one_grapheme_and_preserves_line_endings() {
    let mut buffer = TextBuffer::new(String::from("a雪e\u{301}\r\nnext"));
    buffer.move_to(0, 1, false);
    buffer.toggle_overwrite_mode();
    assert!(buffer.overwrite_mode());

    buffer.type_character('x');
    assert_eq!(buffer.as_str(), "axe\u{301}\r\nnext");
    assert_eq!(buffer.position(), (0, 2));

    buffer.move_to(0, 3, false);
    buffer.type_character('z');
    assert_eq!(buffer.as_str(), "axe\u{301}z\r\nnext");

    buffer.toggle_overwrite_mode();
    assert!(!buffer.overwrite_mode());
    buffer.type_character('!');
    assert_eq!(buffer.as_str(), "axe\u{301}z!\r\nnext");
}

#[test]
fn overwrite_mode_does_not_apply_to_pasted_text_or_selected_ranges() {
    let mut buffer = TextBuffer::new(String::from("abcd"));
    buffer.toggle_overwrite_mode();
    buffer.insert("paste");
    assert_eq!(buffer.as_str(), "pasteabcd");

    buffer.select_all();
    buffer.type_character('x');
    assert_eq!(buffer.as_str(), "x");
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

#[test]
fn wraps_selected_text_with_a_pair_and_undo_restores_the_selection() {
    let mut buffer = TextBuffer::new(String::from("selected"));
    buffer.select_all();
    buffer.type_code_character('(', Indentation::Plain, true);
    assert_eq!(buffer.as_str(), "(selected)");
    assert_eq!(buffer.selected_text(), Some("selected"));

    buffer.history_step(false);
    assert_eq!(buffer.as_str(), "selected");
    assert_eq!(buffer.selected_text(), Some("selected"));
    buffer.history_step(true);
    assert_eq!(buffer.as_str(), "(selected)");
    assert_eq!(buffer.selected_text(), Some("selected"));
}
