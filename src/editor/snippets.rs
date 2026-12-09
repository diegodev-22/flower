//! Provides local Rust and JavaScript-family templates without a language server.
//!
//! Template matching and server completion share a lightweight prefix check
//! at the caret. It examines the current line, so it is not a substitute for
//! a grammar parser.

use std::ops::Range;

use super::text::{TextBuffer, code_indent};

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
    pub(crate) fn label(self, javascript: bool) -> &'static str {
        match (self, javascript) {
            (Self::If, false) => "if condition { … }",
            (Self::For, false) => "for item in iterable { … }",
            (Self::Const, false) => "const NAME: Type = value;",
            (Self::If, true) => "if (condition) { … }",
            (Self::For, true) => "for (const item of iterable) { … }",
            (Self::Const, true) => "const NAME = value;",
        }
    }

    /// Inserts a template and selects its first placeholder for replacement.
    ///
    /// `javascript` selects JavaScript-family syntax; otherwise Rust syntax is
    /// used. Returns `false` without editing if the caret no longer has an
    /// unqualified completion prefix.
    pub(crate) fn apply(self, buffer: &mut TextBuffer, javascript: bool) -> bool {
        let Some(prefix) = completion_prefix(buffer, false).filter(|prefix| !prefix.qualified)
        else {
            return false;
        };
        let range = prefix.range;
        let (before, placeholder, after) = match (self, javascript) {
            (Self::If, false) => ("if ", "condition", " {"),
            (Self::For, false) => ("for ", "item", " in iterable {"),
            (Self::Const, false) => ("const ", "NAME", ": Type = value;"),
            (Self::If, true) => ("if (", "condition", ") {"),
            (Self::For, true) => ("for (const ", "item", " of iterable) {"),
            (Self::Const, true) => ("const ", "NAME", " = value;"),
        };
        let mut text = format!("{before}{placeholder}{after}");
        if !matches!(self, Self::Const) {
            let indent = buffer.current_indent();
            let newline = buffer.line_ending();
            text.push_str(&format!(
                "{newline}{indent}{}{newline}{indent}}}",
                code_indent(indent)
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
    completion_prefix(buffer, false)
        .filter(|prefix| !prefix.qualified)
        .map(|prefix| &buffer.as_str()[prefix.range])
        .filter(move |prefix| manual || prefix.len() >= 2)
        .into_iter()
        .flat_map(|prefix| {
            [Snippet::If, Snippet::For, Snippet::Const]
                .into_iter()
                .filter(move |snippet| snippet.keyword().starts_with(prefix))
        })
}

/// The identifier prefix as a document byte range, plus its qualification state.
pub(crate) struct CompletionPrefix {
    pub(crate) range: Range<usize>,
    pub(crate) qualified: bool,
}

/// Finds a completion prefix in ordinary code on the caret's line.
///
/// Returns `None` inside a word or when the line scan rules out a completion.
/// An empty range is valid, for example immediately after `.` or `::`.
pub(crate) fn completion_prefix(buffer: &TextBuffer, python: bool) -> Option<CompletionPrefix> {
    let caret = buffer.cursor_byte();
    let text = buffer.as_str();
    let is_word = |character: char| character.is_alphanumeric() || matches!(character, '_' | '$');
    let before = &text[..caret];
    let preceding = before.trim_end_matches(is_word);
    let line = preceding.rsplit('\n').next()?;
    if text[caret..].starts_with(is_word) || line.ends_with('\'') || !ends_in_code(line, python) {
        return None;
    }
    let range = preceding.len()..caret;
    if text[range.clone()]
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_digit())
    {
        return None;
    }
    Some(CompletionPrefix {
        range,
        qualified: line.ends_with('.') || line.ends_with("::"),
    })
}

/// Checks whether the current line ends outside a recognized string or comment.
///
/// This is a line-local heuristic for completion, not a parser. It cannot
/// infer a quoting or comment state that began on a preceding line.
fn ends_in_code(line: &str, python: bool) -> bool {
    let mut quote = None;
    let mut comments = 0usize;
    let mut chars = line.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\\' if quote.is_some() => {
                chars.next();
            }
            character if quote == Some(character) => quote = None,
            '"' | '`' if comments == 0 && quote.is_none() => quote = Some(character),
            '\'' if python && quote.is_none() => quote = Some(character),
            '#' if python && quote.is_none() => return false,
            '/' if !python && quote.is_none() && chars.next_if_eq(&'*').is_some() => comments += 1,
            '*' if comments > 0 && chars.next_if_eq(&'/').is_some() => comments -= 1,
            '/' if !python && quote.is_none() && comments == 0 && chars.peek() == Some(&'/') => {
                return false;
            }
            _ => {}
        }
    }
    quote.is_none() && comments == 0
}
