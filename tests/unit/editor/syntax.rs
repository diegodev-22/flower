//! Checks syntax colors and cache invalidation after edits.
//!
//! Multiline grammar constructs verify that partial highlighting and
//! incremental updates carry parser state across logical lines.

use std::path::Path;

use super::{CHECKPOINT_INTERVAL, SyntaxColor, SyntaxHighlight};
use crate::editor::text::TextBuffer;

#[test]
fn colors_common_languages_and_configuration_formats() {
    for (file, source, name, token, color) in [
        (
            "example.py",
            "def greet():\n    return \"hello\"\n",
            "Python",
            "def",
            SyntaxColor::Keyword,
        ),
        (
            "example.mjs",
            "const greeting = \"hello\";\n",
            "JavaScript",
            "const",
            SyntaxColor::Keyword,
        ),
        (
            "example.ts",
            "const greeting: string = \"hello\";\n",
            "TypeScript",
            "const",
            SyntaxColor::Keyword,
        ),
        (
            "example.html",
            "<main id=\"content\"></main>\n",
            "HTML",
            "main",
            SyntaxColor::Keyword,
        ),
        (
            "Cargo.toml",
            "[package]\nname = \"example\"\n",
            "TOML",
            "\"example\"",
            SyntaxColor::String,
        ),
        (
            "Dockerfile",
            "FROM alpine\nRUN echo hello\n",
            "Dockerfile",
            "FROM",
            SyntaxColor::Keyword,
        ),
    ] {
        let syntax = SyntaxHighlight::prepare(Path::new(file), source, false, None, 0, |_| true)
            .unwrap_or_else(|| panic!("no grammar for {file}"));
        assert_eq!(syntax.name(), name, "{file}");
        let byte = source.find(token).expect("token in the fixture");
        let row = source[..byte].bytes().filter(|&byte| byte == b'\n').count();
        let in_line = source[..byte]
            .rsplit('\n')
            .next()
            .expect("token's row")
            .len();
        let run = syntax
            .line(row)
            .iter()
            .find(|run| in_line < run.end)
            .expect("token has a style");
        assert_eq!(run.foreground, color, "{file}::{token}");
    }
}

#[test]
fn highlights_rust_comments_strings_and_keywords_with_distinct_colors() {
    let source = "let x = \"// string\"; // comment\r\n";
    let syntax = SyntaxHighlight::prepare(Path::new("MAIN.RS"), source, false, None, 0, |_| true)
        .expect("Rust grammar");
    for (token, color) in [
        ("let", SyntaxColor::Keyword),
        ("// string", SyntaxColor::String),
        ("// comment", SyntaxColor::Comment),
    ] {
        let byte = source.find(token).expect("test token exists");
        let run = syntax
            .line(0)
            .iter()
            .find(|run| byte < run.end)
            .expect("token has a color");
        assert_eq!(run.foreground, color, "{token}");
    }
    assert!(
        SyntaxHighlight::for_file(Path::new("file.unknown_flower_extension"), "text").is_none()
    );
}

#[test]
fn keeps_multiline_grammar_state_when_publishing_the_first_screen() {
    let source = "/* comment\nlet still_comment = true;\n*/\nlet keyword = true;";
    let mut first_screen = None;
    let full = SyntaxHighlight::prepare(Path::new("main.rs"), source, false, None, 0, |syntax| {
        if syntax.lines.len() == 1 {
            first_screen = Some(syntax.clone());
        }
        true
    })
    .expect("Rust grammar");
    let first_screen = first_screen.expect("first screen published");
    assert_eq!(first_screen.line(0)[0].foreground, SyntaxColor::Comment);
    assert!(first_screen.line(1).is_empty());
    assert!(std::ptr::eq(first_screen.line(0), full.line(0)));
    assert_eq!(full.line(1)[0].foreground, SyntaxColor::Comment);
    assert_eq!(full.line(3)[0].foreground, SyntaxColor::Keyword);
}

#[test]
fn invalidates_downstream_grammar_state_when_a_multiline_comment_is_edited() {
    let prefix = "// header\n".repeat(CHECKPOINT_INTERVAL);
    let mut buffer = TextBuffer::new(format!("{prefix}/* comment\nlet value = 42;\n"));
    let path = Path::new("main.rs");
    let syntax = SyntaxHighlight::prepare(path, buffer.as_str(), false, None, 0, |_| true)
        .expect("Rust grammar");
    let key_row = CHECKPOINT_INTERVAL + 1;
    assert_eq!(syntax.line(key_row)[0].foreground, SyntaxColor::Comment);
    buffer.clear_change();
    buffer.move_to(CHECKPOINT_INTERVAL, 0, false);
    buffer.delete();
    let changed = buffer.change_start().expect("edit tracked");
    assert_eq!(changed, prefix.len());
    let updated =
        SyntaxHighlight::prepare(path, buffer.as_str(), false, Some(&syntax), changed, |_| {
            true
        })
        .expect("Rust grammar");
    assert_eq!(syntax.line(key_row)[0].foreground, SyntaxColor::Comment);
    assert!(std::ptr::eq(syntax.line(0), updated.line(0)));
    assert_eq!(updated.line(key_row)[0].foreground, SyntaxColor::Keyword);
}
