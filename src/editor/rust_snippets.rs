//! Provides local Rust templates that can be inserted without a language server.

use std::ops::Range;

use super::text::{TextBuffer, rust_indent};

#[derive(Clone, Copy)]
pub(crate) enum Snippet {
    If,
    For,
    Const,
}

impl Snippet {
    pub(crate) fn keyword(self) -> &'static str {
        match self {
            Self::If => "if",
            Self::For => "for",
            Self::Const => "const",
        }
    }

    /// Displays the construct and its placeholders in the completion list.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::If => "if condition { … }",
            Self::For => "for item in iterable { … }",
            Self::Const => "const NAME: Type = value;",
        }
    }

    /// Inserts a template with the file's indentation and selects its first placeholder.
    pub(crate) fn apply(self, buffer: &mut TextBuffer) -> bool {
        let Some(range) = prefix_range(buffer) else {
            return false;
        };
        let (before, placeholder, after) = match self {
            Self::If => ("if ", "condition", " {"),
            Self::For => ("for ", "item", " in iterable {"),
            Self::Const => ("const ", "NAME", ": Type = value;"),
        };
        let mut text = format!("{before}{placeholder}{after}");
        if !matches!(self, Self::Const) {
            let indent = buffer.current_indent();
            let newline = buffer.line_ending();
            text.push_str(&format!(
                "{newline}{indent}{}{newline}{indent}}}",
                rust_indent(indent)
            ));
        }
        let anchor = range.start + before.len();
        let caret = anchor + placeholder.len();
        buffer.replace_with_selection(range, &text, caret, Some(anchor), false);
        true
    }
}

/// Finds templates for an identifier prefix, excluding member access and comments.
pub(crate) fn matching(buffer: &TextBuffer, manual: bool) -> impl Iterator<Item = Snippet> + '_ {
    prefix_range(buffer)
        .map(|range| &buffer.as_str()[range])
        .filter(move |prefix| manual || prefix.len() >= 2)
        .into_iter()
        .flat_map(|prefix| {
            [Snippet::If, Snippet::For, Snippet::Const]
                .into_iter()
                .filter(move |snippet| snippet.keyword().starts_with(prefix))
        })
}

fn prefix_range(buffer: &TextBuffer) -> Option<Range<usize>> {
    let caret = buffer.cursor_byte();
    let text = buffer.as_str();
    let is_word = |character: char| character.is_alphanumeric() || character == '_';
    let before = &text[..caret];
    let preceding = before.trim_end_matches(is_word);
    let line = preceding.rsplit('\n').next()?;
    if text[caret..].starts_with(is_word)
        || line.ends_with('.')
        || line.ends_with("::")
        || line.ends_with('\'')
        || line.contains("//")
    {
        return None;
    }
    Some(preceding.len()..caret)
}
