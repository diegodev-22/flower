//! Finds the previous contents of an open file in its own Git worktree.
//!
//! HEAD is the baseline for staged, unstaged, and unsaved edits alike.
//! Untracked or staged new files compare against empty text; ignored files
//! without a committed version do not get change marks.
//! Baseline lookup follows the open file's worktree, which can differ from
//! the repository shown in the source control panel.

use std::{
    ffi::{OsStr, OsString},
    path::Path,
    sync::Arc,
};

use crate::editor::{MAX_FILE_BYTES, editable_text};

use super::{git_command, git_text, run_git};

/// The committed text cached for an editor tab, or an empty new-file baseline.
#[derive(Clone, Default, PartialEq, Eq)]
pub(in crate::app) enum LineBaseline {
    #[default]
    Unavailable,
    New,
    Tracked {
        commit: String,
        text: Option<Arc<str>>,
    },
}

impl LineBaseline {
    /// Returns the comparison text when the file has a usable Git baseline.
    pub(in crate::app) fn text(&self) -> Option<&str> {
        match self {
            Self::Unavailable => None,
            Self::New => Some(""),
            Self::Tracked { text, .. } => text.as_deref(),
        }
    }
}

/// Reuses committed text while HEAD is unchanged and refreshes new-file status.
pub(in crate::app) fn read_line_baseline(path: &Path, cached: LineBaseline) -> LineBaseline {
    probe(path, cached).unwrap_or_default()
}

fn probe(path: &Path, cached: LineBaseline) -> Option<LineBaseline> {
    let directory = path.parent()?;
    let file = path.file_name()?;
    let output = git_command(directory)
        .args([
            "rev-parse",
            "--is-inside-work-tree",
            "--quiet",
            "--verify",
            "HEAD",
        ])
        .output()
        .ok()?;
    let mut lines = std::str::from_utf8(&output.stdout).ok()?.lines();
    if lines.next()? != "true" {
        return None;
    }
    if output.status.success() {
        let commit = lines.next()?;
        if matches!(&cached, LineBaseline::Tracked { commit: old, .. } if old == commit) {
            return Some(cached);
        }
        let entry = run_git(
            directory,
            [
                OsStr::new("ls-tree"),
                OsStr::new("-z"),
                commit.as_ref(),
                "--".as_ref(),
                file,
            ],
        )
        .ok()?;
        if !entry.is_empty() {
            return Some(LineBaseline::Tracked {
                commit: commit.to_owned(),
                text: read_text_blob(directory, &entry),
            });
        }
    } else if output.status.code() != Some(1) {
        return None;
    }
    // check-ignore rejects literal pathspec mode. The ./ prefix keeps a
    // filename beginning with ':' from being treated as pathspec magic.
    let mut relative = OsString::from("./");
    relative.push(file);
    let ignored = git_command(directory)
        .args(["--no-literal-pathspecs", "check-ignore", "-q", "--"])
        .arg(relative)
        .output()
        .ok()?;
    (ignored.status.code() == Some(1)).then_some(LineBaseline::New)
}

fn read_text_blob(directory: &Path, entry: &[u8]) -> Option<Arc<str>> {
    let header_end = entry.iter().position(|&byte| byte == b'\t')?;
    let mut fields = std::str::from_utf8(&entry[..header_end])
        .ok()?
        .split_ascii_whitespace();
    if !matches!(fields.next()?, "100644" | "100755") || fields.next()? != "blob" {
        return None;
    }
    let id = fields.next()?;
    let size: usize = git_text(directory, ["cat-file", "-s", id])
        .ok()?
        .parse()
        .ok()?;
    if size > MAX_FILE_BYTES {
        return None;
    }
    let bytes = run_git(directory, ["cat-file", "blob", id]).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    Some(Arc::from(editable_text(std::str::from_utf8(&bytes).ok()?)))
}
