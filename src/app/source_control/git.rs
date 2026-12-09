//! Runs Git and GitHub CLI operations without a shell or a terminal prompt.
//!
//! Git's NUL-delimited status format preserves path boundaries, including
//! spaces and newlines. Paths used as arguments are literal and kept in the
//! platform's native encoding wherever Git supports it.
//! The application chooses when to run operations and how to display their
//! results; this module translates between commands and repository data.

mod branches;
mod history;
mod line_baseline;
mod revisions;

use std::{
    ffi::{OsStr, OsString},
    fmt, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};

pub(crate) use branches::BranchTarget;
pub(super) use history::History;
pub(crate) use history::{HISTORY_GRAPH_COLUMNS, HistoryRow};
pub(in crate::app) use line_baseline::{LineBaseline, read_line_baseline};
pub(super) use revisions::{CommitDetails, read_commit_details};
pub(crate) use revisions::{CommitFile, ComparisonSource, DiffLine, GitComparison};
use revisions::{compare_commit, compare_worktree, read_commit_files};

#[derive(Default)]
pub(crate) struct Repository {
    pub(crate) root: PathBuf,
    pub(crate) branch: Option<String>,
    pub(super) branch_target: Option<BranchTarget>,
    pub(crate) upstream: bool,
    pub(crate) files: Vec<Change>,
    pub(crate) history: Arc<History>,
    pub(super) branches: Vec<String>,
    pub(super) remotes: Vec<String>,
}

impl Repository {
    /// Returns the history heading's row after the changes heading, entries, and spacer.
    pub(crate) fn history_row(&self) -> usize {
        self.files.len().max(1) + 2
    }
}

pub(crate) struct Change {
    pub(crate) path: OsString,
    pub(crate) index: char,
    pub(crate) worktree: char,
}

impl Change {
    pub(crate) fn staged(&self) -> bool {
        !matches!(self.index, ' ' | '?' | 'U')
            && !matches!(
                (self.index, self.worktree),
                ('A', 'A') | ('D', 'D') | (_, 'U')
            )
    }
}

pub(super) enum Operation {
    Init,
    Stage(OsString),
    Unstage(OsString),
    StageAll,
    UnstageAll,
    Commit(String),
    CreateBranch(String),
    SwitchBranch(String),
    RenameBranch {
        target: BranchTarget,
        name: String,
    },
    DeleteBranch(BranchTarget),
    Fetch,
    Pull,
    Push,
    Sync,
    Publish {
        branch: String,
        remote: String,
    },
    CompareWorktreeFile {
        path: OsString,
        status: char,
        untracked: bool,
    },
    ShowCommit(String),
    CommitFiles(String),
    CompareCommitFile {
        hash: String,
        file: CommitFile,
    },
    GithubAccount,
    GithubLogin,
    GithubCredentials,
    GithubRepo,
    GithubPullRequests,
    GithubNewPullRequest,
}

pub(super) enum OperationOutput {
    Text(String),
    CommitFiles {
        hash: String,
        files: Vec<CommitFile>,
    },
    Comparison(Box<GitComparison>),
}

/// Distinguishes a missing GitHub CLI from a command that ran and failed.
#[derive(Debug)]
pub(super) enum CommandError {
    Git(String),
    Github(String),
    GithubCliMissing,
}

impl fmt::Display for CommandError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Git(error) | Self::Github(error) => formatter.write_str(error),
            Self::GithubCliMissing => formatter.write_str("GitHub CLI executable not found"),
        }
    }
}

impl std::error::Error for CommandError {}

impl Operation {
    /// Identifies commands after which the repository view may need updating.
    pub(super) fn refreshes_repository(&self) -> bool {
        !matches!(
            self,
            Self::CompareWorktreeFile { .. }
                | Self::ShowCommit(_)
                | Self::CommitFiles(_)
                | Self::CompareCommitFile { .. }
                | Self::GithubAccount
                | Self::GithubLogin
        )
    }
}

/// Reads the worktree status without loading branch or history information.
pub(super) fn read_status(directory: &Path) -> Result<Option<(PathBuf, Vec<Change>)>, String> {
    let root = match git_command(directory)
        .args(["rev-parse", "--show-toplevel"])
        .output()
    {
        Ok(output) if output.status.success() => {
            PathBuf::from(path_string(trim_line(&output.stdout)))
        }
        Ok(output)
            if output.status.code() == Some(128)
                && String::from_utf8_lossy(&output.stderr).contains("not a git repository") =>
        {
            return Ok(None);
        }
        Ok(output) => return Err(output_error(&output)),
        Err(error) => return Err(format!("git: {error}")),
    };
    let status = run_git(
        &root,
        [
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "-uall",
        ],
    )?;
    Ok(Some((root, parse_status(&status))))
}

/// Loads the Git panel details using the same file status as the explorer.
pub(super) fn read_repository(
    root: PathBuf,
    files: Vec<Change>,
    previous: Option<&Arc<History>>,
) -> Result<Repository, String> {
    let branch = current_branch(&root).ok();
    let branch_target = branch
        .as_deref()
        .and_then(|name| branches::target(&root, name).ok());
    let upstream = git_text(&root, ["rev-parse", "--verify", "--quiet", "@{upstream}"]).ok();
    let history = History::read(&root, previous, upstream.as_deref())?;
    let remotes = git_text(&root, ["remote"])?
        .lines()
        .map(str::to_owned)
        .collect();
    Ok(Repository {
        root,
        branch,
        branch_target,
        upstream: upstream.is_some(),
        files,
        branches: history.local_branches().map(str::to_owned).collect(),
        history,
        remotes,
    })
}

pub(super) fn execute(
    directory: &Path,
    operation: Operation,
) -> Result<OperationOutput, CommandError> {
    let result = match operation {
        Operation::Init => git_text(directory, ["init"]),
        Operation::Stage(path) => git_text(directory, [OsStr::new("add"), OsStr::new("--"), &path]),
        Operation::Unstage(path) => unstage(directory, &path),
        Operation::StageAll => git_text(directory, ["add", "--all"]),
        Operation::UnstageAll => unstage(directory, OsStr::new(".")),
        Operation::Commit(message) => git_text(directory, ["commit", "-m", &message]),
        Operation::CreateBranch(branch) => git_text(directory, ["switch", "-c", &branch]),
        Operation::SwitchBranch(branch) => {
            git_text(directory, ["switch", "--no-guess", "--", &branch])
        }
        Operation::RenameBranch { target, name } => branches::rename(directory, &target, &name),
        Operation::DeleteBranch(target) => branches::delete(directory, &target),
        Operation::Fetch => git_text(directory, ["fetch", "--all"]),
        Operation::Pull => git_text(directory, ["pull", "--ff-only", "--no-rebase"]),
        Operation::Push => push(directory),
        Operation::Sync => {
            git_text(directory, ["pull", "--ff-only", "--no-rebase"]).and_then(|_| push(directory))
        }
        Operation::Publish { branch, remote } => {
            let reference = format!("refs/heads/{branch}");
            git_text(
                directory,
                [
                    "-c",
                    "push.followTags=false",
                    "push",
                    "--set-upstream",
                    "--",
                    &remote,
                    &reference,
                ],
            )
        }
        Operation::CompareWorktreeFile {
            path,
            status,
            untracked,
        } => {
            let patch = diff(directory, &path, untracked).map_err(CommandError::Git)?;
            return Ok(OperationOutput::Comparison(Box::new(compare_worktree(
                path, status, &patch,
            ))));
        }
        Operation::ShowCommit(hash) => git_text(
            directory,
            [
                "show",
                "--decorate=short",
                "--decorate-refs=refs/heads/*",
                "--format=%s%n%an · %as%+D%n%n%b",
                "--no-ext-diff",
                "--no-textconv",
                &hash,
                "--",
            ],
        ),
        Operation::CommitFiles(hash) => {
            return read_commit_files(directory, &hash)
                .map(|files| OperationOutput::CommitFiles { hash, files })
                .map_err(CommandError::Git);
        }
        Operation::CompareCommitFile { hash, file } => {
            return compare_commit(directory, hash, file)
                .map(|comparison| OperationOutput::Comparison(Box::new(comparison)))
                .map_err(CommandError::Git);
        }
        Operation::GithubAccount => {
            return run_gh(
                directory,
                ["api", "--hostname", "github.com", "user", "--jq", ".login"],
            );
        }
        Operation::GithubLogin => return run_gh(directory, ["--version"]),
        Operation::GithubCredentials => {
            return run_gh(directory, ["auth", "setup-git", "--hostname", "github.com"]);
        }
        Operation::GithubRepo => return run_gh(directory, ["repo", "view", "--web"]),
        Operation::GithubPullRequests => return run_gh(directory, ["pr", "list", "--web"]),
        Operation::GithubNewPullRequest => return run_gh(directory, ["pr", "create", "--web"]),
    };
    result.map(OperationOutput::Text).map_err(CommandError::Git)
}

fn current_branch(directory: &Path) -> Result<String, String> {
    let reference = git_text(directory, ["symbolic-ref", "--quiet", "HEAD"])?;
    reference
        .strip_prefix("refs/heads/")
        .map(str::to_owned)
        .ok_or_else(|| String::from("HEAD does not point to a local branch"))
}

/// Sends only the checked-out branch to its configured upstream.
fn push(directory: &Path) -> Result<String, String> {
    let branch = branches::target(directory, &current_branch(directory)?)?;
    let reference = format!("refs/heads/{}", branch.name);
    let upstream = branch
        .remote
        .ok_or_else(|| String::from("The current branch has no upstream. Publish it first."))?;
    let refspec = format!("{reference}:{}", upstream.reference);
    git_text(
        directory,
        [
            "-c",
            "push.followTags=false",
            "push",
            "--",
            &upstream.name,
            &refspec,
        ],
    )
}

fn unstage(directory: &Path, path: &OsStr) -> Result<String, String> {
    let args: &[&str] = if git_text(directory, ["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok()
    {
        &["restore", "--staged", "--"]
    } else {
        // Before the first commit, there is no HEAD to restore from.
        &["rm", "-r", "--cached", "--"]
    };
    git_text(directory, args.iter().map(OsStr::new).chain([path]))
}

fn parse_status(bytes: &[u8]) -> Vec<Change> {
    bytes
        .split(|&byte| byte == 0)
        .filter_map(|entry| {
            let [index, worktree, b' ', path @ ..] = entry else {
                return None;
            };
            Some(Change {
                path: path_string(path),
                index: *index as char,
                worktree: *worktree as char,
            })
        })
        .collect()
}

fn diff(directory: &Path, path: &OsStr, untracked: bool) -> Result<String, String> {
    if !untracked && git_text(directory, ["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok() {
        let patch = run_git(
            directory,
            [
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--no-color-moved",
                "--diff-algorithm=myers",
                "--unified=1000000",
                "HEAD",
                "--",
            ]
            .into_iter()
            .map(OsStr::new)
            .chain([path]),
        );
        return patch.map(|patch| String::from_utf8_lossy(&patch).into_owned());
    }

    if directory.join(path).symlink_metadata().is_err() {
        return Ok(String::new());
    }
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let output = git_command(directory)
        .args([
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-color-moved",
            "--diff-algorithm=myers",
            "--unified=1000000",
            "--",
            null,
        ])
        .arg(path)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() || output.status.code() == Some(1) && !output.stdout.is_empty() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(output_error(&output))
    }
}

fn git_command(directory: &Path) -> Command {
    let mut command = quiet_command("git", directory);
    command.args(["--no-pager", "--literal-pathspecs", "-c", "color.ui=false"]);
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "Never")
        .env("LC_ALL", "C");
    command
}

fn git_text(
    directory: &Path,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&run_git(directory, args)?)
        .trim_end()
        .to_owned())
}

fn run_git(
    directory: &Path,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
) -> Result<Vec<u8>, String> {
    output(git_command(directory).args(args)).map_err(|error| format!("git: {error}"))
}

fn run_gh(
    directory: &Path,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
) -> Result<OperationOutput, CommandError> {
    let bytes = output(
        quiet_command("gh", directory)
            .env("GH_PROMPT_DISABLED", "1")
            .args(args),
    )
    .map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            CommandError::GithubCliMissing
        } else {
            CommandError::Github(error.to_string())
        }
    })?;
    Ok(OperationOutput::Text(
        String::from_utf8_lossy(&bytes).trim_end().to_owned(),
    ))
}

fn output(command: &mut Command) -> io::Result<Vec<u8>> {
    let output = command.output()?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(io::Error::other(output_error(&output)))
    }
}

fn output_error(output: &std::process::Output) -> String {
    let error = String::from_utf8_lossy(&output.stderr);
    if error.trim().is_empty() {
        output.status.to_string()
    } else {
        error.trim().to_owned()
    }
}

fn quiet_command(program: &str, directory: &Path) -> Command {
    let mut command = Command::new(program);
    command.current_dir(directory).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn trim_line(bytes: &[u8]) -> &[u8] {
    let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    bytes.strip_suffix(b"\r").unwrap_or(bytes)
}

fn path_string(bytes: &[u8]) -> OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        OsStr::from_bytes(bytes).to_os_string()
    }
    #[cfg(not(unix))]
    {
        String::from_utf8_lossy(bytes).into_owned().into()
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/app/source_control/git.rs"]
mod tests;
