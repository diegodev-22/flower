//! Highlights recognized file types using bundled Sublime Text grammars.
//!
//! Grammar state flows across lines so strings and comments remain accurate
//! when they begin above the viewport. The cache parses only as far as needed
//! and can resume near an edit rather than starting at the top on each key.

use std::{path::Path, sync::LazyLock};

use syntect::{
    highlighting::{
        Color, HighlightState, Highlighter, RangedHighlightIterator, StyleModifier, Theme,
        ThemeItem,
    },
    parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet},
};

use super::text::TextBuffer;

const CHECKPOINT_INTERVAL: usize = 64;
const MAX_HIGHLIGHT_BYTES: usize = 512 * 1024;
const MAX_LINE_BYTES: usize = 8 * 1024;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
static THEME: LazyLock<Theme> = LazyLock::new(build_theme);
static HIGHLIGHTER: LazyLock<Highlighter<'static>> = LazyLock::new(|| Highlighter::new(&THEME));

/// A colored run ending at an exclusive byte offset within its source line.
pub(crate) struct SyntaxRun {
    pub(crate) end: usize,
    pub(crate) foreground: [u8; 3],
}

/// Parser and theme state immediately before the next source line.
#[derive(Clone)]
struct Checkpoint {
    byte: usize,
    row: usize,
    parser: ParseState,
    colors: HighlightState,
}

impl Checkpoint {
    fn new(syntax: &SyntaxReference) -> Self {
        Self {
            byte: 0,
            row: 0,
            parser: ParseState::new(syntax),
            colors: HighlightState::new(&HIGHLIGHTER, ScopeStack::new()),
        }
    }
}

/// Stores relative color runs and periodic restart points for one file.
pub(crate) struct SyntaxHighlight {
    checkpoints: Vec<Checkpoint>,
    next: Checkpoint,
    lines: Vec<Vec<SyntaxRun>>,
}

impl SyntaxHighlight {
    /// Chooses a grammar by filename or extension; unknown files stay plain.
    pub(crate) fn for_path(path: &Path) -> Option<Self> {
        let syntax = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| SYNTAXES.find_syntax_by_extension(name))
            .or_else(|| SYNTAXES.find_syntax_by_extension(path.extension()?.to_str()?))
            .filter(|syntax| syntax.name != "Plain Text")?;
        let next = Checkpoint::new(syntax);
        Some(Self {
            checkpoints: vec![next.clone()],
            next,
            lines: Vec::new(),
        })
    }

    /// Prepares the requested rows. Very large buffers stay in plain text.
    pub(crate) fn prepare(&mut self, buffer: &mut TextBuffer, through_row: usize) -> bool {
        if buffer.as_str().len() > MAX_HIGHLIGHT_BYTES {
            return false;
        }
        if let Some(changed) = buffer.take_change()
            && changed < self.next.byte
        {
            let keep = self
                .checkpoints
                .partition_point(|checkpoint| checkpoint.byte <= changed);
            self.checkpoints.truncate(keep);
            self.next = self.checkpoints[keep - 1].clone();
            self.lines.truncate(self.next.row);
        }
        let count = through_row.saturating_sub(self.next.row);
        for line in buffer.as_str()[self.next.byte..]
            .split_inclusive('\n')
            .take(count)
        {
            if self.next.row != 0
                && self.next.row.is_multiple_of(CHECKPOINT_INTERVAL)
                && self
                    .checkpoints
                    .last()
                    .is_some_and(|checkpoint| checkpoint.row != self.next.row)
            {
                self.checkpoints.push(self.next.clone());
            }
            self.lines.push(highlight(line, &mut self.next));
            self.next.byte += line.len();
            self.next.row += 1;
        }
        true
    }

    pub(crate) fn line(&self, row: usize) -> &[SyntaxRun] {
        self.lines.get(row).map_or(&[], Vec::as_slice)
    }
}

fn highlight(line: &str, state: &mut Checkpoint) -> Vec<SyntaxRun> {
    // Do not pass exceptionally long lines to the regex engine. A blank
    // substitute still lets line-scoped tokens in the previous line terminate.
    let oversized = line.len() > MAX_LINE_BYTES;
    let input = if oversized { "\n" } else { line };
    let Ok(operations) = state.parser.parse_line(input, &SYNTAXES) else {
        return Vec::new();
    };
    RangedHighlightIterator::new(&mut state.colors, &operations, input, &HIGHLIGHTER)
        .filter_map(|(style, _, range)| {
            (!oversized).then_some(SyntaxRun {
                end: range.end,
                foreground: [style.foreground.r, style.foreground.g, style.foreground.b],
            })
        })
        .collect()
}

fn build_theme() -> Theme {
    let mut theme = Theme::default();
    theme.settings.foreground = Some(color([232, 232, 232]));
    for (scopes, foreground) in [
        ("keyword, storage", [209, 170, 250]),
        ("string", [167, 223, 161]),
        ("constant", [248, 201, 137]),
        ("entity.name.function, support.function", [139, 217, 232]),
        (
            "entity.name.type, entity.name.struct, support.type",
            [157, 202, 253],
        ),
        (
            "comment, comment string, comment keyword, comment storage, comment constant, comment markup",
            [201, 201, 201],
        ),
    ] {
        if let Ok(scope) = scopes.parse() {
            theme.scopes.push(ThemeItem {
                scope,
                style: StyleModifier {
                    foreground: Some(color(foreground)),
                    ..StyleModifier::default()
                },
            });
        }
    }
    theme
}

fn color([r, g, b]: [u8; 3]) -> Color {
    Color { r, g, b, a: 255 }
}

#[cfg(test)]
mod tests {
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
}
