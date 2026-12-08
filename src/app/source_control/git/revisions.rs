//! Builds aligned Git comparisons for commit history and working-tree changes.
//!
//! A commit is compared with its first parent, or with an empty tree for an
//! initial commit. Working-tree changes compare `HEAD` with the current file.
//! Rows on either side may have no counterpart; blank positions preserve
//! alignment without inventing line numbers for the missing side.

use std::{ffi::OsString, path::Path};

use crate::editor::{
    syntax::{SyntaxHighlight, SyntaxRun},
    text::display_width,
};

use super::{git_text, path_string, run_git};

const MAX_BLOB_BYTES: usize = 1024 * 1024;
const MAX_DIFF_ROWS: usize = 100_000;

/// Identifies the revisions shown by a split comparison.
pub(crate) enum ComparisonSource {
    Commit { hash: String },
    WorkingTree,
}

/// Aligned, syntax-highlighted source lines from two Git revisions.
///
/// Rows on either side may have no counterpart; blank positions preserve
/// alignment without inventing line numbers for the missing side.
pub(crate) struct GitComparison {
    pub(crate) source: ComparisonSource,
    pub(crate) file: CommitFile,
    pub(crate) rows: Vec<[Option<DiffLine>; 2]>,
    pub(crate) widths: [usize; 2],
    pub(crate) digits: [usize; 2],
    pub(crate) notice: Option<&'static str>,
    pub(crate) top: usize,
    pub(crate) left: usize,
    syntax: [Option<SyntaxHighlight>; 2],
}

impl GitComparison {
    pub(crate) fn syntax_line(&self, side: usize, number: usize) -> &[SyntaxRun] {
        self.syntax[side]
            .as_ref()
            .map_or(&[], |syntax| syntax.line(number - 1))
    }
}

/// A commit's full message and first-parent changes. Binary files count as
/// changed files without contributing to the line counts.
#[derive(Default)]
pub(crate) struct CommitDetails {
    pub(crate) message: String,
    pub(crate) files: usize,
    pub(crate) insertions: u64,
    pub(crate) deletions: u64,
}

/// Reads the message and statistics together so they refer to the same revision.
pub(in crate::app::source_control) fn read_commit_details(
    root: &Path,
    hash: &str,
) -> Result<CommitDetails, String> {
    let output = run_git(
        root,
        [
            "show",
            "--format=tformat:%B",
            "--encoding=UTF-8",
            "--no-notes",
            "--no-show-signature",
            "--no-decorate",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--diff-merges=first-parent",
            "--root",
            "--numstat",
            "-z",
            "-M",
            hash,
            "--",
        ],
    )?;
    parse_commit_details(&output).ok_or_else(|| "Unexpected Git commit statistics".to_owned())
}

fn parse_commit_details(output: &[u8]) -> Option<CommitDetails> {
    let delimiter = output.iter().position(|&byte| byte == 0)?;
    let (message, rest) = output.split_at(delimiter);
    let stats = rest[1..].strip_prefix(b"\n").unwrap_or(&rest[1..]);
    let mut details = CommitDetails {
        message: String::from_utf8_lossy(message)
            .trim_end_matches(['\r', '\n'])
            .to_owned(),
        ..CommitDetails::default()
    };
    let stats = stats.strip_suffix(b"\0").unwrap_or(stats);
    if stats.is_empty() {
        return Some(details);
    }
    let mut records = stats.split(|&byte| byte == 0);
    while let Some(record) = records.next() {
        let mut fields = record.splitn(3, |&byte| byte == b'\t');
        let insertions = fields.next()?;
        let deletions = fields.next()?;
        let path = fields.next()?;
        if path.is_empty() {
            // With -z a rename has two separate path fields after the numeric record.
            records.next()?;
            records.next()?;
        }
        details.files += 1;
        if (insertions, deletions) != (b"-", b"-") {
            details.insertions += std::str::from_utf8(insertions).ok()?.parse::<u64>().ok()?;
            details.deletions += std::str::from_utf8(deletions).ok()?.parse::<u64>().ok()?;
        }
    }
    Some(details)
}

#[derive(Clone)]
pub(crate) struct CommitFile {
    pub(crate) status: char,
    pub(crate) path: OsString,
    pub(crate) old_path: Option<OsString>,
    before: Option<Blob>,
    after: Option<Blob>,
}

#[derive(Clone)]
struct Blob {
    id: String,
    submodule: bool,
}

/// One numbered source line. Missing cells in the opposite pane stay blank.
pub(crate) struct DiffLine {
    pub(crate) number: usize,
    pub(crate) text: String,
    pub(crate) changed: bool,
}

/// Reads NUL-delimited paths and both blob IDs, even for renamed files.
pub(super) fn read_commit_files(root: &Path, hash: &str) -> Result<Vec<CommitFile>, String> {
    let bytes = run_git(
        root,
        [
            "diff-tree",
            "--root",
            "--first-parent",
            "-m",
            "-r",
            "--no-commit-id",
            "--raw",
            "--no-abbrev",
            "-M",
            "-z",
            hash,
            "--",
        ],
    )?;
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut fields = bytes
        .strip_suffix(b"\0")
        .unwrap_or(&bytes)
        .split(|&byte| byte == 0);
    let mut files = Vec::new();
    let invalid = || "Unexpected Git commit file list".to_owned();
    while let Some(header) = fields.next() {
        let header = std::str::from_utf8(header).map_err(|_| invalid())?;
        let mut parts = header.trim_start_matches(':').split_whitespace();
        let (Some(old_mode), Some(new_mode), Some(old_id), Some(new_id), Some(status)) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return Err(invalid());
        };
        let status = status.chars().next().ok_or_else(invalid)?;
        let mut path = path_string(fields.next().ok_or_else(invalid)?);
        let old_path = if matches!(status, 'R' | 'C') {
            Some(std::mem::replace(
                &mut path,
                path_string(fields.next().ok_or_else(invalid)?),
            ))
        } else {
            None
        };
        let blob = |mode: &str, id: &str| {
            (mode != "000000").then(|| Blob {
                id: id.to_owned(),
                submodule: mode == "160000",
            })
        };
        files.push(CommitFile {
            status,
            path,
            old_path,
            before: blob(old_mode, old_id),
            after: blob(new_mode, new_id),
        });
    }
    Ok(files)
}

pub(super) fn compare_commit(
    root: &Path,
    hash: String,
    file: CommitFile,
) -> Result<GitComparison, String> {
    let mut result = GitComparison {
        source: ComparisonSource::Commit { hash },
        file,
        rows: Vec::new(),
        widths: [0; 2],
        digits: [1; 2],
        notice: None,
        top: 0,
        left: 0,
        syntax: Default::default(),
    };
    let before = result.file.before.as_ref();
    let after = result.file.after.as_ref();
    for blob in [before, after]
        .into_iter()
        .flatten()
        .filter(|blob| !blob.submodule)
    {
        let size = git_text(root, ["cat-file", "-s", &blob.id])?
            .parse::<usize>()
            .map_err(|error| error.to_string())?;
        if size > MAX_BLOB_BYTES {
            result.notice = Some("git-comparison-too-large");
            break;
        }
    }
    if result.notice.is_some() {
        return Ok(result);
    }
    let mut lines = AlignedLines::default();
    match (before, after) {
        (Some(before), Some(after))
            if !before.submodule && !after.submodule && before.id != after.id =>
        {
            let patch = run_git(
                root,
                [
                    "-c",
                    "diff.suppressBlankEmpty=false",
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-color",
                    "--no-color-moved",
                    "--diff-algorithm=myers",
                    "--unified=1000000",
                    "--output-indicator-old=-",
                    "--output-indicator-new=+",
                    "--output-indicator-context= ",
                    &before.id,
                    &after.id,
                    "--",
                ],
            )?;
            let patch = String::from_utf8_lossy(&patch);
            if patch
                .split('\n')
                .any(|line| line.starts_with("Binary files "))
            {
                result.notice = Some("git-comparison-binary");
            } else if patch.split('\n').count() > MAX_DIFF_ROWS {
                result.notice = Some("git-comparison-too-large");
            } else {
                lines.patch(&patch);
            }
        }
        (Some(before), Some(after))
            if before.id == after.id && before.submodule == after.submodule =>
        {
            let text = read_blob(root, before)?;
            if let Some(text) = checked_text(&text, &mut result.notice) {
                for line in text.lines() {
                    lines.context(line);
                }
                result.notice = Some("git-comparison-unchanged");
            }
        }
        _ => {
            for (side, blob) in [before, after].into_iter().enumerate() {
                if let Some(blob) = blob {
                    let text = read_blob(root, blob)?;
                    if let Some(text) = checked_text(&text, &mut result.notice) {
                        for line in text.lines() {
                            lines.change(side, line);
                        }
                    }
                }
            }
        }
    }
    if result
        .notice
        .is_some_and(|notice| notice != "git-comparison-unchanged")
    {
        return Ok(result);
    }
    Ok(finish_comparison(result, lines))
}

/// Builds a split comparison from a working-tree diff against `HEAD`.
pub(super) fn compare_worktree(path: OsString, status: char, patch: &str) -> GitComparison {
    let mut result = GitComparison {
        source: ComparisonSource::WorkingTree,
        file: CommitFile {
            status,
            path,
            old_path: None,
            before: None,
            after: None,
        },
        rows: Vec::new(),
        widths: [0; 2],
        digits: [1; 2],
        notice: None,
        top: 0,
        left: 0,
        syntax: Default::default(),
    };
    if patch
        .split('\n')
        .any(|line| line.starts_with("Binary files ") || line.starts_with("GIT binary patch"))
    {
        result.notice = Some("git-comparison-binary");
        return result;
    }
    if patch.split('\n').count() > MAX_DIFF_ROWS {
        result.notice = Some("git-comparison-too-large");
        return result;
    }
    let mut lines = AlignedLines::default();
    lines.patch(patch);
    finish_comparison(result, lines)
}

fn finish_comparison(mut result: GitComparison, mut lines: AlignedLines) -> GitComparison {
    lines.flush();
    result.rows = lines.rows;
    result.digits = lines
        .numbers
        .map(|count| count.max(1).ilog10() as usize + 1);
    result.top = result
        .rows
        .iter()
        .position(|row| row.iter().flatten().any(|line| line.changed))
        .unwrap_or_default()
        .saturating_sub(3);
    // Parse each revision in source order so padding in the split view does
    // not shift syntax ranges or interrupt multiline strings and comments.
    let mut revisions = [String::new(), String::new()];
    for row in &result.rows {
        for (side, line) in row.iter().enumerate() {
            if let Some(line) = line {
                result.widths[side] = result.widths[side].max(display_width(&line.text));
                revisions[side].push_str(&line.text);
                revisions[side].push('\n');
            }
        }
    }
    let current_path = Path::new(&result.file.path);
    let previous_path = result
        .file
        .old_path
        .as_ref()
        .map_or(current_path, Path::new);
    let [previous, current] = revisions;
    result.syntax = [(previous_path, previous), (current_path, current)]
        .map(|(path, text)| SyntaxHighlight::for_snapshot(path, &text));
    if result.rows.is_empty() && result.notice.is_none() {
        result.notice = Some("git-comparison-unchanged");
    }
    result
}

fn read_blob(root: &Path, blob: &Blob) -> Result<Vec<u8>, String> {
    if blob.submodule {
        Ok(format!("Subproject commit {}\n", blob.id).into_bytes())
    } else {
        run_git(root, ["cat-file", "blob", &blob.id])
    }
}

fn checked_text<'a>(
    bytes: &'a [u8],
    notice: &mut Option<&'static str>,
) -> Option<std::borrow::Cow<'a, str>> {
    if bytes.contains(&0) {
        *notice = Some("git-comparison-binary");
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    if text.lines().count() > MAX_DIFF_ROWS {
        *notice = Some("git-comparison-too-large");
        return None;
    }
    Some(text)
}

#[derive(Default)]
struct AlignedLines {
    rows: Vec<[Option<DiffLine>; 2]>,
    pending: [Vec<DiffLine>; 2],
    numbers: [usize; 2],
}

impl AlignedLines {
    /// With full context, all text rows follow the first hunk header.
    fn patch(&mut self, patch: &str) {
        for line in patch
            .lines()
            .skip_while(|line| !line.starts_with("@@ "))
            .skip(1)
        {
            if let Some(text) = line.strip_prefix(' ') {
                self.context(text);
            } else if let Some(text) = line.strip_prefix('-') {
                self.change(0, text);
            } else if let Some(text) = line.strip_prefix('+') {
                self.change(1, text);
            }
        }
    }

    fn line(&mut self, side: usize, text: &str, changed: bool) -> DiffLine {
        self.numbers[side] += 1;
        DiffLine {
            number: self.numbers[side],
            text: text.to_owned(),
            changed,
        }
    }

    fn context(&mut self, text: &str) {
        self.flush();
        let before = self.line(0, text, false);
        let after = self.line(1, text, false);
        self.rows.push([Some(before), Some(after)]);
    }

    fn change(&mut self, side: usize, text: &str) {
        let line = self.line(side, text, true);
        self.pending[side].push(line);
    }

    /// Aligns replacements and pads the shorter side up to the next context row.
    fn flush(&mut self) {
        let [mut before, mut after] = self.pending.each_mut().map(|lines| lines.drain(..));
        for _ in 0..before.len().max(after.len()) {
            self.rows.push([before.next(), after.next()]);
        }
    }
}
