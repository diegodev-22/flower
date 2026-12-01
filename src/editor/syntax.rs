//! Detects and highlights file types using the bundled syntect grammars.
//!
//! Grammar state flows across lines so strings and comments remain accurate
//! when they begin above the viewport. The cache parses only as far as needed
//! and can resume near an edit rather than starting at the top on each key.

use std::{
    path::Path,
    sync::LazyLock,
    time::{Duration, Instant},
};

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

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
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
    name: &'static str,
    checkpoints: Vec<Checkpoint>,
    next: Checkpoint,
    lines: Vec<Vec<SyntaxRun>>,
}

impl SyntaxHighlight {
    /// Chooses a grammar by filename, extension, or a recognized first line.
    ///
    /// Uses the open buffer so first-line detection does not reread the file.
    /// Unknown files and files explicitly recognized as plain text stay plain.
    pub(crate) fn for_file(path: &Path, text: &str) -> Option<Self> {
        let syntax = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| SYNTAXES.find_syntax_by_extension(name))
            .or_else(|| {
                let extension = path.extension()?.to_str()?;
                SYNTAXES.find_syntax_by_extension(extension).or_else(|| {
                    let alias = match extension.to_ascii_lowercase().as_str() {
                        "mjs" | "cjs" | "jsx" => "js",
                        "mts" | "cts" => "ts",
                        _ => return None,
                    };
                    SYNTAXES.find_syntax_by_extension(alias)
                })
            })
            .or_else(|| {
                let first = text.lines().next()?;
                if first.len() <= MAX_LINE_BYTES {
                    SYNTAXES.find_syntax_by_first_line(first)
                } else {
                    None
                }
            })
            .filter(|syntax| syntax.name != "Plain Text")?;
        let next = Checkpoint::new(syntax);
        Some(Self {
            name: &syntax.name,
            checkpoints: vec![next.clone()],
            next,
            lines: Vec::new(),
        })
    }

    /// Returns the grammar's display name even if the buffer is too large to color.
    pub(crate) fn name(&self) -> &'static str {
        self.name
    }

    /// Prepares the requested rows and reports whether any still need parsing.
    ///
    /// An optional time budget limits work to whole lines. A zero budget
    /// invalidates stale colors immediately while deferring any parsing.
    pub(crate) fn prepare(
        &mut self,
        buffer: &mut TextBuffer,
        through_row: usize,
        budget: Option<Duration>,
    ) -> bool {
        let oversized = buffer.as_str().len() > MAX_HIGHLIGHT_BYTES;
        if let Some(changed) = buffer.take_change() {
            let changed = if oversized { 0 } else { changed };
            if oversized {
                // Oversized files intentionally render without syntax colors.
                self.lines.clear();
            }
            if changed < self.next.byte {
                let keep = self
                    .checkpoints
                    .partition_point(|checkpoint| checkpoint.byte <= changed);
                self.checkpoints.truncate(keep);
                self.next = self.checkpoints[keep - 1].clone();
            }
        }
        if oversized {
            return false;
        }
        let started = Instant::now();
        let count = through_row.saturating_sub(self.next.row);
        for line in buffer.as_str()[self.next.byte..]
            .split_inclusive('\n')
            .take(count)
        {
            if budget.is_some_and(|limit| started.elapsed() >= limit) {
                return true;
            }
            if self.next.row != 0
                && self.next.row.is_multiple_of(CHECKPOINT_INTERVAL)
                && self
                    .checkpoints
                    .last()
                    .is_some_and(|checkpoint| checkpoint.row != self.next.row)
            {
                self.checkpoints.push(self.next.clone());
            }
            let runs = highlight(line, &mut self.next);
            if self.next.row < self.lines.len() {
                // Keep existing colors visible until their replacements are ready.
                self.lines[self.next.row] = runs;
            } else if self.next.row == self.lines.len() {
                self.lines.push(runs);
            }
            self.next.byte += line.len();
            self.next.row += 1;
        }
        false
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
        ("entity.name.tag, markup.heading", [209, 170, 250]),
        (
            "entity.other.attribute-name, support.type.property-name",
            [139, 217, 232],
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
#[path = "../../tests/unit/editor/syntax.rs"]
mod tests;
