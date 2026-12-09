//! Detects and highlights file types using the bundled syntect grammars.
//!
//! Grammar state flows across lines so strings and comments remain accurate
//! when they begin above the viewport. The worker can publish the first screen
//! before completing the cache, or resume near an edit from a prior checkpoint.
//! Highlight runs are separate from layout; a renderer can clip or wrap a
//! line without changing how the grammar interprets it.

pub(crate) mod worker;

use std::{
    path::Path,
    sync::{Arc, LazyLock},
};

use syntect::{
    highlighting::{
        Color, HighlightState, Highlighter, RangedHighlightIterator, StyleModifier, Theme,
        ThemeItem,
    },
    parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet},
};

const CHECKPOINT_INTERVAL: usize = 64;
const MAX_HIGHLIGHT_BYTES: usize = 512 * 1024;
const MAX_LINE_BYTES: usize = 8 * 1024;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
static THEME: LazyLock<Theme> = LazyLock::new(build_theme);
static HIGHLIGHTER: LazyLock<Highlighter<'static>> = LazyLock::new(|| Highlighter::new(&THEME));

/// A syntax color role resolved against the active palette at render time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SyntaxColor {
    Plain,
    Keyword,
    String,
    Constant,
    Function,
    Type,
    Comment,
}

impl SyntaxColor {
    const ALL: [Self; 7] = [
        Self::Plain,
        Self::Keyword,
        Self::String,
        Self::Constant,
        Self::Function,
        Self::Type,
        Self::Comment,
    ];

    // Syntect stores RGB values, so use its red channel as a role index. This
    // keeps highlighting checkpoints and runs independent of the UI theme.
    fn encode(self) -> Color {
        Color {
            r: self as u8,
            g: 0,
            b: 0,
            a: 255,
        }
    }

    fn decode(color: Color) -> Self {
        Self::ALL
            .get(usize::from(color.r))
            .copied()
            .unwrap_or(Self::Plain)
    }
}

/// A syntax run ending at an exclusive byte offset within its source line.
pub(crate) struct SyntaxRun {
    pub(crate) end: usize,
    pub(crate) foreground: SyntaxColor,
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
#[derive(Clone)]
pub(crate) struct SyntaxHighlight {
    name: &'static str,
    checkpoints: Vec<Arc<Checkpoint>>,
    lines: Vec<Arc<[SyntaxRun]>>,
}

impl SyntaxHighlight {
    /// Highlights a read-only source snapshot with the same limits as the editor.
    pub(crate) fn for_snapshot(path: &Path, text: &str) -> Option<Self> {
        if text.is_empty() || text.len() > MAX_HIGHLIGHT_BYTES {
            return None;
        }
        Self::prepare(path, text, false, None, 0, |_| true)
    }

    /// Chooses a grammar by filename, extension, or a recognized first line.
    ///
    /// Uses the open buffer so first-line detection does not reread the file.
    /// Unknown files and files explicitly recognized as plain text stay plain.
    fn for_file(path: &Path, text: &str) -> Option<Self> {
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
        Some(Self {
            name: &syntax.name,
            checkpoints: vec![Arc::new(Checkpoint::new(syntax))],
            lines: Vec::new(),
        })
    }

    /// Returns the grammar's display name even if the buffer is too large to color.
    pub(crate) fn name(&self) -> &'static str {
        self.name
    }

    /// Builds a snapshot, reusing colors before the last safe checkpoint.
    ///
    /// `changed` is the earliest changed logical line's byte offset relative to
    /// the previous snapshot. A first-line edit can change the detected grammar.
    /// `progress` receives the snapshot after each row when more input remains.
    /// Returning `false` abandons the parse.
    fn prepare(
        path: &Path,
        text: &str,
        oversized: bool,
        previous: Option<&Self>,
        changed: usize,
        mut progress: impl FnMut(&Self) -> bool,
    ) -> Option<Self> {
        let mut snapshot = if let Some(previous) = previous.filter(|_| changed > 0 && !oversized) {
            let keep = previous
                .checkpoints
                .partition_point(|checkpoint| checkpoint.byte <= changed);
            let checkpoints = &previous.checkpoints[..keep];
            let row = checkpoints.last()?.row;
            Self {
                name: previous.name,
                checkpoints: checkpoints.to_vec(),
                lines: previous.lines[..row].to_vec(),
            }
        } else {
            Self::for_file(path, text)?
        };
        if !oversized {
            let mut state = snapshot.checkpoints.last()?.as_ref().clone();
            for line in text[state.byte..].split_inclusive('\n') {
                if state.row.is_multiple_of(CHECKPOINT_INTERVAL)
                    && snapshot
                        .checkpoints
                        .last()
                        .is_some_and(|last| last.row != state.row)
                {
                    snapshot.checkpoints.push(Arc::new(state.clone()));
                }
                snapshot.lines.push(highlight(line, &mut state).into());
                state.byte += line.len();
                state.row += 1;
                if state.byte < text.len() && !progress(&snapshot) {
                    return None;
                }
            }
        }
        Some(snapshot)
    }

    pub(crate) fn line(&self, row: usize) -> &[SyntaxRun] {
        self.lines.get(row).map_or(&[], AsRef::as_ref)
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
    let mut runs: Vec<SyntaxRun> = Vec::new();
    for (style, _, range) in
        RangedHighlightIterator::new(&mut state.colors, &operations, input, &HIGHLIGHTER)
    {
        if oversized {
            continue;
        }
        let foreground = SyntaxColor::decode(style.foreground);
        if let Some(last) = runs.last_mut().filter(|last| last.foreground == foreground) {
            last.end = range.end;
        } else {
            runs.push(SyntaxRun {
                end: range.end,
                foreground,
            });
        }
    }
    runs
}

fn build_theme() -> Theme {
    use SyntaxColor::{Comment, Constant, Function, Keyword, Plain, String, Type};

    let mut theme = Theme::default();
    theme.settings.foreground = Some(Plain.encode());
    for (scopes, foreground) in [
        ("keyword, storage", Keyword),
        ("string", String),
        ("constant", Constant),
        ("entity.name.function, support.function", Function),
        ("entity.name.type, entity.name.struct, support.type", Type),
        ("entity.name.tag, markup.heading", Keyword),
        (
            "entity.other.attribute-name, support.type.property-name",
            Function,
        ),
        (
            "comment, comment string, comment keyword, comment storage, comment constant, comment markup",
            Comment,
        ),
    ] {
        if let Ok(scope) = scopes.parse() {
            theme.scopes.push(ThemeItem {
                scope,
                style: StyleModifier {
                    foreground: Some(foreground.encode()),
                    ..StyleModifier::default()
                },
            });
        }
    }
    theme
}

#[cfg(test)]
#[path = "../../tests/unit/editor/syntax.rs"]
mod tests;
