//! Runs Git and GitHub CLI operations without a shell or a terminal prompt.
//!
//! Git's NUL-delimited status format preserves path boundaries, including
//! spaces and newlines. Paths used as arguments are literal and kept in the
//! platform's native encoding wherever Git supports it.

use std::{
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Default)]
pub(crate) struct Repository {
    pub(crate) root: PathBuf,
    pub(crate) branch: Option<String>,
    pub(crate) upstream: bool,
    pub(crate) ahead: u32,
    pub(crate) behind: u32,
    pub(crate) files: Vec<Change>,
    pub(crate) commits: Vec<Commit>,
    pub(super) branches: Vec<String>,
    pub(super) remotes: Vec<String>,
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

pub(crate) struct Commit {
    pub(crate) hash: String,
    pub(crate) summary: String,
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
    Fetch,
    Pull,
    Push,
    Sync,
    Publish { branch: String, remote: String },
    Diff { path: OsString, untracked: bool },
    ShowCommit(String),
    GithubAccount,
    GithubCredentials,
    GithubRepo,
    GithubPullRequests,
    GithubNewPullRequest,
}

impl Operation {
    pub(super) fn view(&self) -> Option<&'static str> {
        match self {
            Self::Diff { .. } => Some("git-diff"),
            Self::ShowCommit(_) => Some("git-commit-details"),
            Self::GithubAccount => Some("github-account"),
            _ => None,
        }
    }
}

/// Loads the repository containing `directory`, including unborn branches.
pub(super) fn inspect(directory: &Path) -> Result<Option<Repository>, String> {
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
            "status",
            "--porcelain=v1",
            "--branch",
            "-z",
            "--no-renames",
            "-uall",
        ],
    )?;
    let mut status = status.splitn(2, |&byte| byte == 0);
    let (ahead, behind) = divergence(status.next().unwrap_or_default());
    let branch = current_branch(&root).ok();
    let upstream = git_text(&root, ["rev-parse", "--verify", "--quiet", "@{upstream}"]).is_ok();
    let branches = git_text(
        &root,
        ["for-each-ref", "--format=%(refname:lstrip=2)", "refs/heads"],
    )?
    .lines()
    .map(str::to_owned)
    .collect();
    let remotes = git_text(&root, ["remote"])?
        .lines()
        .map(str::to_owned)
        .collect();
    let commits = if git_text(&root, ["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok() {
        git_text(&root, ["log", "-50", "--format=%H%x09%h %s"])?
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(hash, summary)| Commit {
                hash: hash.to_owned(),
                summary: summary.to_owned(),
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(Some(Repository {
        root,
        branch,
        upstream,
        ahead,
        behind,
        files: parse_status(status.next().unwrap_or_default()),
        commits,
        branches,
        remotes,
    }))
}

pub(super) fn execute(directory: &Path, operation: Operation) -> Result<String, String> {
    match operation {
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
        Operation::Fetch => git_text(directory, ["fetch", "--all"]),
        Operation::Pull => git_text(directory, ["pull", "--ff-only", "--no-rebase"]),
        Operation::Push => push(directory),
        Operation::Sync => {
            git_text(directory, ["pull", "--ff-only", "--no-rebase"])?;
            push(directory)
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
        Operation::Diff { path, untracked } => diff(directory, &path, untracked),
        Operation::ShowCommit(hash) => git_text(
            directory,
            ["show", "--no-ext-diff", "--no-textconv", &hash, "--"],
        ),
        Operation::GithubAccount => run_gh(
            directory,
            ["api", "--hostname", "github.com", "user", "--jq", ".login"],
        ),
        Operation::GithubCredentials => {
            run_gh(directory, ["auth", "setup-git", "--hostname", "github.com"])
        }
        Operation::GithubRepo => run_gh(directory, ["repo", "view", "--web"]),
        Operation::GithubPullRequests => run_gh(directory, ["pr", "list", "--web"]),
        Operation::GithubNewPullRequest => run_gh(directory, ["pr", "create", "--web"]),
    }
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
    let reference = format!("refs/heads/{}", current_branch(directory)?);
    let tracking = git_text(
        directory,
        [
            "for-each-ref",
            "--format=%(upstream:remotename)%00%(upstream:remoteref)",
            &reference,
        ],
    )?;
    let (remote, destination) = tracking
        .split_once('\0')
        .filter(|(remote, destination)| {
            !remote.is_empty() && *remote != "." && !destination.is_empty()
        })
        .ok_or_else(|| String::from("The current branch has no upstream. Publish it first."))?;
    let refspec = format!("{reference}:{destination}");
    git_text(
        directory,
        [
            "-c",
            "push.followTags=false",
            "push",
            "--",
            remote,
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

/// Extracts the optional ahead/behind counts from the status branch header.
fn divergence(header: &[u8]) -> (u32, u32) {
    let text = String::from_utf8_lossy(header);
    let Some((_, counts)) = text
        .strip_suffix(']')
        .and_then(|text| text.rsplit_once(" ["))
    else {
        return (0, 0);
    };
    let parse = |prefix| {
        counts
            .split(", ")
            .find_map(|part| part.strip_prefix(prefix))
            .and_then(|count| count.parse().ok())
            .unwrap_or(0)
    };
    (parse("ahead "), parse("behind "))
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
    let args = |staged: bool| {
        ["diff", "--no-ext-diff", "--no-textconv"]
            .into_iter()
            .chain(staged.then_some("--staged"))
            .chain(["--"])
            .map(OsStr::new)
            .chain([path])
    };
    if untracked {
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let output = git_command(directory)
            .args(["diff", "--no-index", "--no-ext-diff", "--", null])
            .arg(path)
            .output()
            .map_err(|error| error.to_string())?;
        if output.status.success() || output.status.code() == Some(1) && !output.stdout.is_empty() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(output_error(&output))
        }
    } else {
        let staged = git_text(directory, args(true))?;
        let unstaged = git_text(directory, args(false))?;
        Ok(format!("{staged}\n{unstaged}"))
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
) -> Result<String, String> {
    let bytes = output(
        quiet_command("gh", directory)
            .env("GH_PROMPT_DISABLED", "1")
            .args(args),
    )
    .map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            "GitHub CLI (gh) is not installed or is not on PATH.".to_owned()
        } else {
            format!("gh: {error}")
        }
    })?;
    Ok(String::from_utf8_lossy(&bytes).trim_end().to_owned())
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
#[path = "../../../tests/unit/app/git.rs"]
mod tests;
