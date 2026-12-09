//! Converts UTF-16 positions and plain-text LSP completion edits.
//!
//! Decode positions against the request snapshot before passing suggestions
//! to the editor. The application checks that the snapshot is still current
//! before applying a suggestion.

use std::ops::Range;

use serde_json::{Value, json};

use crate::editor::text::TextBuffer;

/// A completion item with its primary replacement and optional companion edits.
pub(crate) struct Suggestion {
    pub(crate) label: String,
    pub(crate) edit: Edit,
    pub(crate) additional: Vec<Edit>,
}

/// A replacement expressed as a byte range in the request snapshot.
pub(crate) struct Edit {
    pub(crate) range: Range<usize>,
    pub(crate) text: String,
}

impl Suggestion {
    /// Applies the main edit and any imports as a single undoable operation.
    ///
    /// Returns `false` without modifying the buffer if ranges are invalid or
    /// overlapping, the inserted text contains unsupported control characters,
    /// or the result exceeds the size limit. Inserted text uses the buffer's
    /// line endings.
    pub(crate) fn apply(self, buffer: &mut TextBuffer) -> bool {
        let source = buffer.as_str();
        let newline = buffer.line_ending();
        let mut edits: Vec<_> = self
            .additional
            .into_iter()
            .map(|edit| (edit, false))
            .collect();
        edits.push((self.edit, true));
        edits.sort_by_key(|(edit, _)| (edit.range.start, edit.range.end));
        let start = edits[0].0.range.start;
        let mut previous = start;
        let mut insertion = String::new();
        let mut caret = start;
        for (edit, primary) in edits {
            let Some(untouched) = source.get(previous..edit.range.start) else {
                return false;
            };
            if source.get(edit.range.clone()).is_none()
                || edit.text.chars().any(|character| {
                    character.is_control() && !matches!(character, '\n' | '\r' | '\t')
                })
            {
                return false;
            }
            insertion.push_str(untouched);
            let text = edit.text.replace("\r\n", "\n").replace('\r', "\n");
            insertion.push_str(&text.replace('\n', newline));
            previous = edit.range.end;
            if primary {
                caret = start + insertion.len();
            }
        }
        if source.len() - (previous - start) + insertion.len() > super::MAX_DOCUMENT_BYTES {
            return false;
        }
        buffer.replace_with_caret(start..previous, &insertion, caret, false);
        true
    }
}

/// Encodes a zero-based line and its prefix as an LSP position.
///
/// `prefix` is the text between the start of that line and the caret. Its
/// UTF-16 code unit count may differ from both its byte length and cell width.
pub(crate) fn position(line: usize, prefix: &str) -> Value {
    json!({"line": line, "character": prefix.encode_utf16().count()})
}

/// Decodes plain-text suggestions from an item array or a completion list.
///
/// `caret` must be a UTF-8 byte boundary in `source`. Items with unsupported
/// insertion formats or replacement ranges are skipped.
pub(crate) fn suggestions(result: &Value, source: &str, caret: usize) -> Vec<Suggestion> {
    let Some(items) = result.as_array().or_else(|| result["items"].as_array()) else {
        return Vec::new();
    };
    let lines: Vec<_> = std::iter::once(0)
        .chain(source.match_indices('\n').map(|(byte, _)| byte + 1))
        .collect();
    let word = |character: char| character.is_alphanumeric() || character == '_';
    let start = source[..caret].trim_end_matches(word).len();
    let end = source.len() - source[caret..].trim_start_matches(word).len();
    let mut items: Vec<_> = items.iter().collect();
    items.sort_by_key(|item| item["sortText"].as_str().or_else(|| item["label"].as_str()));
    items
        .into_iter()
        .filter_map(|item| {
            let label = item["label"].as_str()?;
            if label.is_empty() || item["insertTextFormat"].as_u64() == Some(2) {
                return None;
            }
            let edit = if let Some(edit) = item.get("textEdit") {
                decode_edit(edit, source, &lines)?
            } else {
                Edit {
                    range: start..end,
                    text: item["insertText"].as_str().unwrap_or(label).to_owned(),
                }
            };
            let additional = match item["additionalTextEdits"].as_array() {
                Some(edits) => edits
                    .iter()
                    .map(|edit| decode_edit(edit, source, &lines))
                    .collect::<Option<_>>()?,
                None => Vec::new(),
            };
            (edit.range.contains(&caret) || edit.range.end == caret).then(|| Suggestion {
                label: label.to_owned(),
                edit,
                additional,
            })
        })
        .take(100)
        .collect()
}

fn decode_edit(edit: &Value, source: &str, lines: &[usize]) -> Option<Edit> {
    let range = edit.get("range").or_else(|| edit.get("replace"))?;
    let start = byte_at(&range["start"], source, lines)?;
    let end = byte_at(&range["end"], source, lines)?;
    (start <= end).then_some(Edit {
        range: start..end,
        text: edit["newText"].as_str()?.to_owned(),
    })
}

/// Resolves an LSP position without accepting an offset within a surrogate pair.
fn byte_at(position: &Value, source: &str, lines: &[usize]) -> Option<usize> {
    let row = usize::try_from(position["line"].as_u64()?).ok()?;
    let units = usize::try_from(position["character"].as_u64()?).ok()?;
    let start = *lines.get(row)?;
    let end = lines.get(row + 1).map_or(source.len(), |next| next - 1);
    let line = &source[start..end];
    let line = line.strip_suffix('\r').unwrap_or(line);
    let mut column = 0;
    for (byte, character) in line.char_indices() {
        if column == units {
            return Some(start + byte);
        }
        column += character.len_utf16();
        if column > units {
            return None;
        }
    }
    (column == units).then_some(start + line.len())
}

#[cfg(test)]
#[path = "../../tests/unit/lsp/completion.rs"]
mod tests;
