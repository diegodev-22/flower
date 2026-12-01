//! Checks syntax colors and cache invalidation after edits.

use std::path::Path;

use super::{CHECKPOINT_INTERVAL, SyntaxHighlight};
use crate::editor::text::{Movement, TextBuffer};

#[test]
fn colors_common_languages_and_configuration_formats() {
    for (file, source, name, token, color) in [
        (
            "example.py",
            "def greet():\n    return \"hello\"\n",
            "Python",
            "def",
            [209, 170, 250],
        ),
        (
            "example.mjs",
            "const greeting = \"hello\";\n",
            "JavaScript",
            "const",
            [209, 170, 250],
        ),
        (
            "example.ts",
            "const greeting: string = \"hello\";\n",
            "TypeScript",
            "const",
            [209, 170, 250],
        ),
        (
            "example.html",
            "<main id=\"content\"></main>\n",
            "HTML",
            "main",
            [209, 170, 250],
        ),
        (
            "Cargo.toml",
            "[package]\nname = \"example\"\n",
            "TOML",
            "\"example\"",
            [167, 223, 161],
        ),
        (
            "Dockerfile",
            "FROM alpine\nRUN echo hello\n",
            "Dockerfile",
            "FROM",
            [209, 170, 250],
        ),
    ] {
        let mut syntax = SyntaxHighlight::for_file(Path::new(file), source)
            .unwrap_or_else(|| panic!("no grammar for {file}"));
        assert_eq!(syntax.name(), name, "{file}");
        let mut buffer = TextBuffer::new(source.to_owned());
        assert!(!syntax.prepare(&mut buffer, source.lines().count(), None));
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
    let mut syntax = SyntaxHighlight::for_file(Path::new("MAIN.RS"), source).expect("Rust grammar");
    let mut buffer = TextBuffer::new(source.to_owned());
    assert!(!syntax.prepare(&mut buffer, 1, None));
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
    assert!(SyntaxHighlight::for_file(Path::new("file.unknown_noria_extension"), "text").is_none());
}

#[test]
fn invalidates_downstream_grammar_state_when_a_multiline_comment_is_edited() {
    let mut buffer = TextBuffer::new(format!(
        "/* comment\n{}let value = 42;\n",
        "\n".repeat(CHECKPOINT_INTERVAL)
    ));
    let mut syntax =
        SyntaxHighlight::for_file(Path::new("main.rs"), buffer.as_str()).expect("Rust grammar");
    let key_row = CHECKPOINT_INTERVAL + 1;
    assert!(!syntax.prepare(&mut buffer, key_row + 1, None));
    assert_eq!(syntax.line(key_row)[0].foreground, [201, 201, 201]);
    buffer.select_all();
    buffer.navigate(Movement::DocumentStart, false);
    buffer.delete();
    assert!(syntax.prepare(&mut buffer, key_row + 1, Some(std::time::Duration::ZERO)));
    assert_eq!(syntax.line(0)[0].foreground, [201, 201, 201]);
    assert_eq!(syntax.line(key_row)[0].foreground, [201, 201, 201]);
    assert!(!syntax.prepare(&mut buffer, key_row + 1, None));
    assert!(
        !syntax
            .line(0)
            .iter()
            .any(|run| run.foreground == [201, 201, 201])
    );
    assert_eq!(syntax.line(key_row)[0].foreground, [209, 170, 250]);
}
