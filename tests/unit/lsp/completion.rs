//! Verifies LSP completion ranges with CRLF and UTF-16 surrogate pairs.
//!
//! Tests use decoded edits directly to check byte positions and ensure
//! companion edits are replayed with the suggestion as one undo entry.

use super::{position, suggestions};
use crate::editor::text::TextBuffer;
use serde_json::json;

#[test]
fn converts_utf16_edits_and_rejects_a_split_surrogate() {
    let source = "first\r\n🦀foo";
    assert_eq!(position(1, "🦀f"), json!({"line": 1, "character": 3}));
    let range = |start| {
        json!({
            "start": {"line": 1, "character": start},
            "end": {"line": 1, "character": 5}
        })
    };
    let items = json!({"items": [
        {"label": "invalid", "textEdit": {"range": range(1), "newText": "bad"}},
        {"label": "format", "textEdit": {"range": range(2), "newText": "format"}}
    ]});
    let items = suggestions(&items, source, source.len());
    assert_eq!(items.len(), 1);
    assert_eq!(&source[items[0].edit.range.clone()], "foo");
    assert_eq!(items[0].edit.text, "format");
}

#[test]
fn applies_import_and_completion_as_one_undo_step() {
    let source = "fn main() {\r\n    Thi\r\n}";
    let mut buffer = TextBuffer::new(source.to_owned());
    buffer.move_to(1, 7, false);
    let items = json!([{
        "label": "Thing",
        "textEdit": {"range": {
            "start": {"line": 1, "character": 4},
            "end": {"line": 1, "character": 7}
        }, "newText": "Thing"},
        "additionalTextEdits": [{"range": {
            "start": {"line": 0, "character": 0},
            "end": {"line": 0, "character": 0}
        }, "newText":"use crate::Thing;\n"}]
    }]);
    let item = suggestions(&items, source, buffer.cursor_byte()).remove(0);
    assert!(item.apply(&mut buffer));
    assert_eq!(
        buffer.as_str(),
        "use crate::Thing;\r\nfn main() {\r\n    Thing\r\n}"
    );
    assert_eq!(buffer.position(), (2, 9));
    buffer.history_step(false);
    assert_eq!(buffer.as_str(), source);
    assert_eq!(buffer.position(), (1, 7));
}
