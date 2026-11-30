//! Checks syntax colors and cache invalidation after edits.

use std::path::Path;

use super::{CHECKPOINT_INTERVAL, SyntaxHighlight};
use crate::editor::text::{Movement, TextBuffer};

#[test]
fn highlights_rust_comments_strings_and_keywords_with_distinct_colors() {
    let mut syntax = SyntaxHighlight::for_path(Path::new("MAIN.RS")).expect("Rust grammar");
    let source = "let x = \"// string\"; // comment\r\n";
    let mut buffer = TextBuffer::new(source.to_owned());
    assert!(syntax.prepare(&mut buffer, 1));
    for (token, color) in [
        ("let", [209, 170, 250]),
        ("// string", [167, 223, 161]),
        ("// comment", [201, 201, 201]),
    ] {
        let byte = source.find(token).expect("test token exists");
        let run = syntax
            .line(0)
            .iter()
            .find(|run| byte < run.end)
            .expect("token has a color");
        assert_eq!(run.foreground, color, "{token}");
    }
    assert!(SyntaxHighlight::for_path(Path::new("file.unknown_noria_extension")).is_none());
}

#[test]
fn invalidates_downstream_grammar_state_when_a_multiline_comment_is_edited() {
    let mut syntax = SyntaxHighlight::for_path(Path::new("main.rs")).expect("Rust grammar");
    let mut buffer = TextBuffer::new(format!(
        "/* comment\n{}let value = 42;\n",
        "\n".repeat(CHECKPOINT_INTERVAL)
    ));
    let key_row = CHECKPOINT_INTERVAL + 1;
    assert!(syntax.prepare(&mut buffer, key_row + 1));
    assert_eq!(syntax.line(key_row)[0].foreground, [201, 201, 201]);
    buffer.select_all();
    buffer.navigate(Movement::DocumentStart, false);
    buffer.delete();
    assert!(syntax.prepare(&mut buffer, key_row + 1));
    assert_eq!(syntax.line(key_row)[0].foreground, [209, 170, 250]);
}
