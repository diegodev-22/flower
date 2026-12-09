//! Coordinates the source control panel and serializes background Git jobs.
//!
//! The open project takes precedence over the active file as a repository
//! context. Results from a previous project never replace the current view.
//! Panel state belongs to the application, while repository commands run in
//! the background and publish results for the workbench to consume.

mod git;
mod hover;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use ratatui::layout::Position;

use crate::{editor::text::TextBuffer, i18n::Message, ui::Screen};

use super::{App, Focus, Overlay, STATUS_DURATION};
pub(crate) use git::{
    BranchTarget, CommitFile, ComparisonSource, DiffLine, GitComparison, HISTORY_GRAPH_COLUMNS,
    HistoryRow, Repository,
};
use git::{CommandError, Operation, OperationOutput};
pub(super) use git::{LineBaseline, read_line_baseline};

/// A Git change shown in the explorer, ordered by priority in mixed folders.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum GitDecoration {
    Untracked,
    Added,
    Modified,
    Conflict,
}

impl GitDecoration {
    /// Returns the Git badge used for a file; directories use a dot instead.
    pub(crate) fn badge(self) -> &'static str {
        match self {
            Self::Untracked => "U",
            Self::Added => "A",
            Self::Modified => "M",
            Self::Conflict => "!",
        }
    }
}

/// The official installation command on Windows, or guide URL elsewhere.
pub(crate) const GITHUB_CLI_INSTALL: &str = if cfg!(windows) {
    "winget install --id GitHub.cli -e"
} else {
    "https://cli.github.com/"
};

const GITHUB_LOGIN_ARGS: &[&str] = &["auth", "login", "--hostname", "github.com", "--web"];

/// Returns the same sign-in command that Flower can launch from the Git menu.
pub(crate) fn github_login_command() -> String {
    format!("gh {}", GITHUB_LOGIN_ARGS.join(" "))
}

/// A button or keyboard shortcut in the GitHub CLI setup guide.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GithubSetupAction {
    CopyInstall,
    CopySignIn,
    Close,
}

/// A source control action selected from a menu, list, or button.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GitAction {
    Toggle,
    Expand,
    Refresh,
    Init,
    StageAll,
    UnstageAll,
    Commit,
    CreateBranch,
    SwitchBranch,
    RenameBranch,
    DeleteBranch,
    Fetch,
    Pull,
    Push,
    Sync,
    Publish,
    GithubAccount,
    GithubLogin,
    GithubCredentials,
    GithubRepo,
    GithubPullRequests,
    GithubNewPullRequest,
    Output,
    Stage(usize),
    Unstage(usize),
    Diff(usize),
    ShowCommit(usize),
    CommitDetails(usize),
    CompareCommitFile(usize, usize),
}

impl GitAction {
    /// Returns the localized action's message identifier.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Toggle => "git-toggle",
            Self::Expand => "git-expand",
            Self::Refresh => "git-refresh",
            Self::Init => "git-init",
            Self::StageAll => "git-stage-all",
            Self::UnstageAll => "git-unstage-all",
            Self::Commit => "git-commit",
            Self::CreateBranch => "git-create-branch",
            Self::SwitchBranch => "git-switch-branch",
            Self::RenameBranch => "git-rename-branch",
            Self::DeleteBranch => "git-delete-branch",
            Self::Fetch => "git-fetch",
            Self::Pull => "git-pull",
            Self::Push => "git-push",
            Self::Sync => "git-sync",
            Self::Publish => "git-publish",
            Self::GithubAccount => "github-account",
            Self::GithubLogin => "github-login",
            Self::GithubCredentials => "github-credentials",
            Self::GithubRepo => "github-repo",
            Self::GithubPullRequests => "github-pull-requests",
            Self::GithubNewPullRequest => "github-new-pull-request",
            Self::Output => "git-output",
            Self::Stage(_) => "git-stage",
            Self::Unstage(_) => "git-unstage",
            Self::Diff(_) | Self::CompareCommitFile(..) => "git-diff",
            Self::ShowCommit(_) | Self::CommitDetails(_) => "git-commit-details",
        }
    }
}

/// The actions shown in the current branch's context menu.
pub(crate) const BRANCH_MENU_ACTIONS: [GitAction; 2] =
    [GitAction::RenameBranch, GitAction::DeleteBranch];

/// The active GitHub setup, repository chooser, branch dialog, or command output.
pub(crate) enum GitDialog {
    GithubSetup {
        feedback: Option<Message>,
    },
    Branch {
        rename: Option<Box<BranchTarget>>,
        input: TextBuffer,
        left: usize,
    },
    BranchMenu {
        target: BranchTarget,
        anchor: Position,
        selected: usize,
    },
    ConfirmDeleteBranch(BranchTarget),
    Choices {
        action: GitAction,
        items: Vec<String>,
        selected: usize,
    },
    Output {
        title: &'static str,
        text: String,
        top: usize,
        left: usize,
    },
}

/// Owns the docked panel view and pending Git and GitHub operations.
pub(crate) struct SourceControl {
    pub(crate) visible: bool,
    pub(crate) expanded: bool,
    pub(crate) height: Option<u16>,
    pub(crate) top: usize,
    pub(crate) editing_message: bool,
    pub(crate) message: TextBuffer,
    pub(crate) message_left: usize,
    pub(crate) repo: Option<Repository>,
    pub(crate) notice: Option<Message>,
    notice_deadline: Option<Instant>,
    pub(crate) comparison: Option<Box<GitComparison>>,
    pub(crate) hover: hover::CommitHover,
    expanded_commits: HashMap<String, ExpandedCommit>,
    comparison_requested: bool,
    decorations: HashMap<PathBuf, GitDecoration>,
    context: Option<PathBuf>,
    job: Option<Job>,
    queued: Option<(GitAction, Operation)>,
    next_refresh: Option<Instant>,
    last_output: Option<LastOutput>,
}

/// Stores expanded files by commit hash and tracks their position in the current graph.
struct ExpandedCommit {
    row: usize,
    files: Vec<CommitFile>,
}

impl ExpandedCommit {
    fn row_count(&self) -> usize {
        self.files.len().max(1)
    }
}

/// Keeps the latest output or setup instructions available from the panel.
#[derive(Clone)]
enum LastOutput {
    Command(&'static str, String),
    GithubSetup,
}

impl Default for SourceControl {
    fn default() -> Self {
        Self {
            visible: false,
            expanded: false,
            height: None,
            top: 0,
            editing_message: false,
            message: TextBuffer::new(String::new()),
            message_left: 0,
            repo: None,
            notice: None,
            notice_deadline: None,
            comparison: None,
            hover: hover::CommitHover::default(),
            expanded_commits: HashMap::new(),
            comparison_requested: false,
            decorations: HashMap::new(),
            context: None,
            job: None,
            queued: None,
            next_refresh: None,
            last_output: None,
        }
    }
}

struct Job {
    context: PathBuf,
    operation: Option<GitAction>,
    include_details: bool,
    completion: Receiver<Completion>,
}

struct Completion {
    operation: Option<Result<OperationOutput, CommandError>>,
    snapshot: Option<Result<Snapshot, String>>,
}

struct Snapshot {
    decorations: HashMap<PathBuf, GitDecoration>,
    repository: Result<Option<Repository>, String>,
}

impl Snapshot {
    /// Prepares path lookups and rolls changes up to folders even if they are collapsed.
    fn read(
        context: &Path,
        include_details: bool,
        previous: Option<(&Path, &Arc<git::History>)>,
    ) -> Result<Self, String> {
        let mut decorations = HashMap::<PathBuf, GitDecoration>::new();
        let repository = if let Some((root, files)) = git::read_status(context)? {
            // Git and the explorer may spell the same Windows path differently.
            let canonical_root = root.canonicalize().unwrap_or_else(|_| root.clone());
            for file in &files {
                let path = canonical_root.join(&file.path);
                if !path.starts_with(context) {
                    continue;
                }
                let change = match (file.index, file.worktree) {
                    ('?', '?') => GitDecoration::Untracked,
                    ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D') => GitDecoration::Conflict,
                    ('A', _) => GitDecoration::Added,
                    _ => GitDecoration::Modified,
                };
                for path in path.ancestors().take_while(|path| *path != context) {
                    if decorations
                        .get(path)
                        .is_some_and(|&current| current >= change)
                    {
                        break;
                    }
                    decorations.insert(path.to_path_buf(), change);
                }
            }
            if include_details {
                let history = previous
                    .filter(|(old_root, _)| *old_root == root)
                    .map(|(_, history)| history);
                git::read_repository(root, files, history).map(Some)
            } else {
                Ok(None)
            }
        } else {
            Ok(None)
        };
        Ok(Self {
            repository,
            decorations,
        })
    }
}

impl SourceControl {
    /// Replaces the Git panel notice and starts its five-second display period.
    pub(crate) fn set_notice(&mut self, notice: Option<Message>) {
        self.notice_deadline = notice.as_ref().map(|_| Instant::now() + STATUS_DURATION);
        self.notice = notice;
    }

    /// Clears an expired Git panel notice and reports whether to redraw.
    pub(crate) fn expire_notice(&mut self, now: Instant) -> bool {
        if self.notice_deadline.is_some_and(|deadline| now >= deadline) {
            self.set_notice(None);
            return true;
        }
        false
    }

    /// Returns the time at which the current notice should disappear.
    pub(crate) fn notice_deadline(&self) -> Option<Instant> {
        self.notice_deadline
    }

    /// Looks up the decoration for an explorer entry by its absolute path.
    pub(crate) fn decoration(&self, path: &Path) -> Option<GitDecoration> {
        self.decorations.get(path).copied()
    }

    fn update_repository(&mut self, result: Result<Option<Repository>, String>) {
        match result {
            Ok(repo) => {
                match self.repo.as_ref().zip(repo.as_ref()) {
                    Some((old, new)) if old.root == new.root => {
                        if !self.expanded_commits.is_empty()
                            && !Arc::ptr_eq(&old.history, &new.history)
                        {
                            let mut expanded = std::mem::take(&mut self.expanded_commits);
                            for (row, entry) in new.history.rows.iter().enumerate() {
                                if let Some(commit) = &entry.commit
                                    && let Some((hash, mut entry)) =
                                        expanded.remove_entry(&commit.hash)
                                {
                                    entry.row = row;
                                    self.expanded_commits.insert(hash, entry);
                                }
                                if expanded.is_empty() {
                                    break;
                                }
                            }
                        }
                    }
                    _ => {
                        self.expanded_commits.clear();
                        self.hover = hover::CommitHover::default();
                    }
                }
                self.repo = repo;
                self.scroll(0, 0);
            }
            Err(error) => {
                self.repo = None;
                self.expanded_commits.clear();
                self.hover = hover::CommitHover::default();
                self.set_notice(Some(Message::error("git-error", error)));
            }
        }
    }

    /// Returns whether a user command is running or waiting on a status read.
    pub(crate) fn busy(&self) -> bool {
        self.queued.is_some() || self.job.as_ref().is_some_and(|job| job.operation.is_some())
    }

    /// Returns whether the event loop should check for a worker result.
    pub(crate) fn needs_poll(&self) -> bool {
        self.job.is_some()
    }

    /// Clears state tied to the previous repository context.
    ///
    /// A running job may still finish, but its result retains the old context
    /// and is checked before being shown.
    fn set_context(&mut self, context: &Path) {
        if self.context.as_deref() != Some(context) {
            self.context = Some(context.to_path_buf());
            self.repo = None;
            self.expanded_commits.clear();
            self.hover = hover::CommitHover::default();
            self.close_comparison();
            self.set_notice(None);
            self.decorations.clear();
            self.top = 0;
            self.message = TextBuffer::new(String::new());
            self.message_left = 0;
            self.last_output = None;
            self.queued = None;
            self.next_refresh = None;
        }
    }

    /// Schedules a status read or an explicit action, one job at a time.
    ///
    /// An action can wait behind a status read. No second action is queued
    /// when a command is already running or another command is waiting.
    fn start(&mut self, action: Option<(GitAction, Operation)>) {
        if let Some(job) = &self.job {
            // Finish reading the previous snapshot before mutating the index.
            // Mouse actions already captured their path or ref, not a row index.
            if job.operation.is_none() && self.queued.is_none() {
                self.queued = action;
            }
            return;
        }
        let Some(context) = self.context.clone() else {
            return;
        };
        let directory = self
            .repo
            .as_ref()
            .map_or_else(|| context.clone(), |repo| repo.root.clone());
        let operation = action.as_ref().map(|(action, _)| *action);
        let include_details = self.visible || action.is_some();
        let update = action
            .as_ref()
            .is_none_or(|(_, operation)| operation.refreshes_repository());
        let previous = self.repo.as_ref().map(|repo| Arc::clone(&repo.history));
        let (send, completion) = mpsc::channel();
        let snapshot_path = context.clone();
        match thread::Builder::new().spawn(move || {
            let operation = action.map(|(_, operation)| git::execute(&directory, operation));
            let previous = previous
                .as_ref()
                .map(|history| (directory.as_path(), history));
            let snapshot =
                update.then(|| Snapshot::read(&snapshot_path, include_details, previous));
            let _ = send.send(Completion {
                operation,
                snapshot,
            });
        }) {
            Ok(_) => {
                self.next_refresh = Some(Instant::now() + Duration::from_secs(3));
                self.job = Some(Job {
                    context,
                    operation,
                    include_details,
                    completion,
                })
            }
            Err(error) => self.set_notice(Some(Message::error("git-error", error))),
        }
    }

    /// Scrolls through the change and commit rows by `delta` terminal rows.
    pub(crate) fn scroll(&mut self, delta: isize, height: u16) {
        self.top = self
            .top
            .saturating_add_signed(delta)
            .min(self.last_row(height));
    }

    /// Returns the last origin that fills the list without scrolling past its end.
    pub(super) fn last_row(&self, height: u16) -> usize {
        self.list_len().saturating_sub(usize::from(height))
    }

    /// Includes the visible children of expanded commits in the scrollbar range.
    pub(crate) fn list_len(&self) -> usize {
        self.repo.as_ref().map_or(0, |repo| {
            repo.history_row() + 1 + repo.history.rows.len().max(1) + self.expanded_row_count()
        })
    }

    fn expanded_row_count(&self) -> usize {
        self.expanded_commits
            .values()
            .map(ExpandedCommit::row_count)
            .sum()
    }

    /// Jumps to a graph row before the viewport, then gives its remaining display offset.
    pub(crate) fn history_start(&self, display_offset: usize) -> (usize, usize) {
        // The viewport can be at most one expanded list's worth of rows earlier
        // in the graph than its display offset. Account for children before the jump.
        let start = display_offset.saturating_sub(self.expanded_row_count());
        let preceding: usize = self
            .expanded_commits
            .values()
            .filter(|entry| entry.row < start)
            .map(ExpandedCommit::row_count)
            .sum();
        (start, display_offset - start - preceding)
    }

    pub(crate) fn commit_files(&self, hash: &str) -> Option<&[CommitFile]> {
        self.expanded_commits
            .get(hash)
            .map(|entry| entry.files.as_slice())
    }

    pub(super) fn close_comparison(&mut self) {
        self.comparison = None;
        self.comparison_requested = false;
    }
}

impl App {
    /// Updates the tooltip request from the latest rendered commit targets.
    pub(crate) fn update_commit_hover(&mut self, screen: &Screen, now: Instant) {
        let target = self.hovered_git_commit(screen).and_then(|(index, _)| {
            let repo = self.git.repo.as_ref()?;
            let commit = repo.history.rows.get(index)?.commit.as_ref()?;
            Some((repo.root.as_path(), commit.hash.as_str()))
        });
        self.git.hover.update(target, now);
    }

    /// Uses the open project, then the active file's folder, then the launch directory.
    pub(super) fn workspace_directory(&self) -> &Path {
        self.explorer
            .as_ref()
            .map(|explorer| explorer.root.as_path())
            .or_else(|| self.active_tab().and_then(|tab| tab.path().parent()))
            .unwrap_or(&self.cwd)
    }

    pub(super) fn refresh_source_control(&mut self, force: bool) {
        if self.git.visible || self.explorer.is_some() {
            let context = self.workspace_directory().to_path_buf();
            self.git.set_context(&context);
            if force
                || self
                    .git
                    .next_refresh
                    .is_none_or(|deadline| Instant::now() >= deadline)
            {
                self.git.start(None);
            }
        }
    }

    /// Integrates a completed job without blocking the editor or replacing a newer view.
    pub(crate) fn poll_source_control(&mut self) -> bool {
        let Some(job) = &self.git.job else {
            return false;
        };
        let result = job.completion.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return false;
        }
        let job_context = job.context.clone();
        let action = job.operation;
        let include_details = job.include_details;
        self.git.job = None;
        if job_context != self.workspace_directory() {
            self.git.queued = None;
            self.refresh_source_control(true);
            return true;
        }
        let Ok(result) = result else {
            self.git.set_notice(Some(Message::new("git-worker-closed")));
            self.git.queued = None;
            if matches!(action, Some(GitAction::CompareCommitFile(..))) {
                self.git.comparison_requested = false;
            }
            return true;
        };
        if let Some(snapshot) = result.snapshot {
            match snapshot {
                Ok(snapshot) => {
                    self.git.decorations = snapshot.decorations;
                    if include_details {
                        self.git.update_repository(snapshot.repository);
                    }
                }
                Err(error) => {
                    self.git.decorations.clear();
                    if include_details {
                        self.git.update_repository(Err(error));
                    }
                }
            }
        }
        if let (Some(action), Some(operation)) = (action, result.operation) {
            let requested = !matches!(action, GitAction::CompareCommitFile(..))
                || std::mem::take(&mut self.git.comparison_requested);
            match operation {
                Ok(OperationOutput::CommitFiles { hash, files }) => {
                    if let Some(row) = self.git.repo.as_ref().and_then(|repo| {
                        repo.history.rows.iter().position(|entry| {
                            entry
                                .commit
                                .as_ref()
                                .is_some_and(|commit| commit.hash == hash)
                        })
                    }) {
                        self.git
                            .expanded_commits
                            .insert(hash, ExpandedCommit { row, files });
                    }
                }
                Ok(OperationOutput::Comparison(comparison)) => {
                    if requested && matches!(self.overlay, Overlay::None) {
                        self.dismiss_completion();
                        self.git.comparison = Some(comparison);
                        self.focus = Focus::Editor;
                        self.scroll_drag = None;
                        self.selecting_text = false;
                        self.status = None;
                    }
                }
                Ok(OperationOutput::Text(_)) if action == GitAction::GithubLogin => {
                    self.launch_console(false, Some(("gh", GITHUB_LOGIN_ARGS)));
                }
                Ok(OperationOutput::Text(text))
                    if matches!(
                        action,
                        GitAction::CommitDetails(_) | GitAction::GithubAccount
                    ) =>
                {
                    self.show_git_output(action.label(), text);
                }
                Ok(OperationOutput::Text(text)) => {
                    self.git.set_notice(Some(Message::new("git-done")));
                    if !text.is_empty() {
                        self.git.last_output = Some(LastOutput::Command(action.label(), text));
                    }
                    if action == GitAction::Commit {
                        self.git.message = TextBuffer::new(String::new());
                        self.git.message_left = 0;
                    }
                    self.refresh_active();
                }
                Err(CommandError::GithubCliMissing) => {
                    self.git
                        .set_notice(Some(Message::new("github-cli-missing")));
                    self.show_github_setup();
                }
                Err(CommandError::Git(error)) if requested => {
                    self.git
                        .set_notice(Some(Message::error("git-error", &error)));
                    self.show_git_output(action.label(), error);
                }
                Err(CommandError::Github(error)) => {
                    self.git
                        .set_notice(Some(Message::error("github-cli-error", &error)));
                    self.show_git_output(action.label(), error);
                }
                Err(CommandError::Git(_)) => {}
            }
        }
        if let Some(action) = self.git.queued.take() {
            self.git.start(Some(action));
        } else if !include_details && self.git.visible {
            self.refresh_source_control(true);
        }
        true
    }

    /// Starts a user-selected Git or GitHub action, or opens its input dialog.
    pub(super) fn git_action(&mut self, action: GitAction) {
        self.overlay = Overlay::None;
        match action {
            GitAction::Toggle => {
                if self.settings.preferences.hide_explorer {
                    self.set_status(Some(Message::new("git-sidebar-hidden")));
                    return;
                }
                self.git.visible = !self.git.visible;
                if self.git.visible {
                    self.focus = Focus::Git;
                    self.git.editing_message = false;
                    self.refresh_source_control(true);
                } else if self.focus == Focus::Git {
                    self.focus = self.workspace_focus();
                }
                return;
            }
            GitAction::Expand => {
                self.git.expanded = !self.git.expanded;
                return;
            }
            GitAction::Refresh => {
                self.git.set_notice(None);
                self.git.hover = hover::CommitHover::default();
                self.git.visible = true;
                self.refresh_source_control(true);
                return;
            }
            GitAction::Output => {
                match self.git.last_output.clone() {
                    Some(LastOutput::Command(title, text)) => self.show_git_output(title, text),
                    Some(LastOutput::GithubSetup) => self.show_github_setup(),
                    None => {}
                }
                return;
            }
            _ => {}
        }
        if self.git.busy() {
            return;
        }
        let context = self.workspace_directory().to_path_buf();
        self.git.set_context(&context);
        self.git.set_notice(None);
        let operation = match action {
            GitAction::GithubAccount => Operation::GithubAccount,
            GitAction::GithubLogin => Operation::GithubLogin,
            GitAction::GithubCredentials => Operation::GithubCredentials,
            GitAction::GithubRepo => Operation::GithubRepo,
            GitAction::GithubPullRequests => Operation::GithubPullRequests,
            GitAction::GithubNewPullRequest => Operation::GithubNewPullRequest,
            GitAction::Init if self.git.repo.is_none() && !self.git.needs_poll() => Operation::Init,
            _ => {
                let Some(repo) = &self.git.repo else {
                    self.git.visible = true;
                    self.refresh_source_control(true);
                    return;
                };
                match action {
                    GitAction::Commit => {
                        let message = self.git.message.as_str().trim();
                        if message.is_empty() || !repo.files.iter().any(git::Change::staged) {
                            self.git
                                .set_notice(Some(Message::new(if message.is_empty() {
                                    "git-message-required"
                                } else {
                                    "git-stage-required"
                                })));
                            return;
                        }
                        self.git.editing_message = false;
                        Operation::Commit(message.to_owned())
                    }
                    GitAction::CreateBranch => {
                        self.overlay = Overlay::Git(Box::new(GitDialog::Branch {
                            rename: None,
                            input: TextBuffer::new(String::new()),
                            left: 0,
                        }));
                        return;
                    }
                    GitAction::SwitchBranch | GitAction::Publish => {
                        let items = if action == GitAction::SwitchBranch {
                            repo.branches
                                .iter()
                                .filter(|name| Some(*name) != repo.branch.as_ref())
                                .cloned()
                                .collect()
                        } else {
                            repo.remotes.clone()
                        };
                        if items.is_empty() || action == GitAction::Publish && repo.branch.is_none()
                        {
                            self.git.set_notice(Some(Message::new("git-no-choices")));
                        } else {
                            self.overlay = Overlay::Git(Box::new(GitDialog::Choices {
                                action,
                                items,
                                selected: 0,
                            }));
                        }
                        return;
                    }
                    GitAction::StageAll => Operation::StageAll,
                    GitAction::UnstageAll => Operation::UnstageAll,
                    GitAction::Stage(index)
                    | GitAction::Unstage(index)
                    | GitAction::Diff(index) => {
                        let Some(file) = repo.files.get(index) else {
                            return;
                        };
                        match action {
                            GitAction::Stage(_) => Operation::Stage(file.path.clone()),
                            GitAction::Unstage(_) => Operation::Unstage(file.path.clone()),
                            _ => Operation::CompareWorktreeFile {
                                path: file.path.clone(),
                                status: if file.index == '?' {
                                    'U'
                                } else if file.worktree != ' ' {
                                    file.worktree
                                } else {
                                    file.index
                                },
                                untracked: file.index == '?',
                            },
                        }
                    }
                    GitAction::ShowCommit(index) | GitAction::CommitDetails(index) => {
                        let Some(commit) = repo
                            .history
                            .rows
                            .get(index)
                            .and_then(|row| row.commit.as_ref())
                        else {
                            return;
                        };
                        if action == GitAction::CommitDetails(index) {
                            Operation::ShowCommit(commit.hash.clone())
                        } else if self.git.expanded_commits.remove(&commit.hash).is_some() {
                            return;
                        } else {
                            Operation::CommitFiles(commit.hash.clone())
                        }
                    }
                    GitAction::CompareCommitFile(index, file) => {
                        let Some(commit) = repo
                            .history
                            .rows
                            .get(index)
                            .and_then(|row| row.commit.as_ref())
                        else {
                            return;
                        };
                        let Some(file) = self
                            .git
                            .commit_files(&commit.hash)
                            .and_then(|files| files.get(file))
                        else {
                            return;
                        };
                        let operation = Operation::CompareCommitFile {
                            hash: commit.hash.clone(),
                            file: file.clone(),
                        };
                        self.git.comparison_requested = true;
                        operation
                    }
                    GitAction::Fetch => Operation::Fetch,
                    GitAction::Pull | GitAction::Sync => {
                        if !repo.upstream {
                            self.git
                                .set_notice(Some(Message::new("git-upstream-required")));
                            return;
                        }
                        if self.git_has_dirty_documents() {
                            return;
                        }
                        if action == GitAction::Pull {
                            Operation::Pull
                        } else {
                            Operation::Sync
                        }
                    }
                    GitAction::Push if repo.upstream => Operation::Push,
                    GitAction::Push => {
                        self.git
                            .set_notice(Some(Message::new("git-upstream-required")));
                        return;
                    }
                    _ => return,
                }
            }
        };
        self.git.start(Some((action, operation)));
    }

    /// Opens the context menu for the branch displayed under the pointer.
    pub(super) fn git_branch_menu(&mut self, anchor: Position) {
        if self.git.busy() || self.git.context.as_deref() != Some(self.workspace_directory()) {
            return;
        }
        let Some(target) = self
            .git
            .repo
            .as_ref()
            .and_then(|repo| repo.branch_target.clone())
        else {
            return;
        };
        self.dismiss_completion();
        self.focus = Focus::Git;
        self.git.editing_message = false;
        self.overlay = Overlay::Git(Box::new(GitDialog::BranchMenu {
            target,
            anchor,
            selected: 0,
        }));
    }

    /// Copies only the requested setup step and keeps the guide visible.
    pub(super) fn github_setup_action(&mut self, action: GithubSetupAction) {
        let Overlay::Git(dialog) = &mut self.overlay else {
            return;
        };
        let GitDialog::GithubSetup { feedback } = dialog.as_mut() else {
            return;
        };
        let (result, copied) = match action {
            GithubSetupAction::CopyInstall => (
                self.clipboard.copy(GITHUB_CLI_INSTALL),
                if cfg!(windows) {
                    "github-cli-install-copied"
                } else {
                    "github-cli-link-copied"
                },
            ),
            GithubSetupAction::CopySignIn => (
                self.clipboard.copy(&github_login_command()),
                "github-cli-sign-in-copied",
            ),
            GithubSetupAction::Close => {
                self.overlay = Overlay::None;
                return;
            }
        };
        *feedback = Some(match result {
            Ok(()) => Message::new(copied),
            Err(error) => Message::error("status-clipboard-error", error),
        });
    }

    pub(super) fn submit_git_dialog(&mut self) {
        let Overlay::Git(dialog) = &self.overlay else {
            return;
        };
        let (action, operation) = match dialog.as_ref() {
            GitDialog::GithubSetup { .. } => return,
            GitDialog::BranchMenu {
                target, selected, ..
            } => {
                let target = target.clone();
                self.overlay = Overlay::Git(Box::new(match BRANCH_MENU_ACTIONS[*selected] {
                    GitAction::RenameBranch => {
                        let mut input = TextBuffer::new(target.name.clone());
                        input.select_all();
                        GitDialog::Branch {
                            rename: Some(Box::new(target)),
                            input,
                            left: 0,
                        }
                    }
                    _ => GitDialog::ConfirmDeleteBranch(target),
                }));
                return;
            }
            GitDialog::ConfirmDeleteBranch(target) => (
                GitAction::DeleteBranch,
                Operation::DeleteBranch(target.clone()),
            ),
            GitDialog::Branch { rename, input, .. } => {
                let branch = input.as_str().trim();
                if branch.is_empty() || branch.starts_with('-') {
                    return;
                }
                if let Some(target) = rename {
                    (
                        GitAction::RenameBranch,
                        Operation::RenameBranch {
                            target: target.as_ref().clone(),
                            name: branch.to_owned(),
                        },
                    )
                } else {
                    (
                        GitAction::CreateBranch,
                        Operation::CreateBranch(branch.to_owned()),
                    )
                }
            }
            GitDialog::Choices {
                action: GitAction::SwitchBranch,
                items,
                selected,
            } => (
                GitAction::SwitchBranch,
                Operation::SwitchBranch(items[*selected].clone()),
            ),
            GitDialog::Choices {
                action: GitAction::Publish,
                items,
                selected,
            } => {
                let Some(branch) = self.git.repo.as_ref().and_then(|repo| repo.branch.clone())
                else {
                    return;
                };
                (
                    GitAction::Publish,
                    Operation::Publish {
                        branch,
                        remote: items[*selected].clone(),
                    },
                )
            }
            _ => {
                self.overlay = Overlay::None;
                return;
            }
        };
        if matches!(action, GitAction::SwitchBranch | GitAction::DeleteBranch)
            && self.git_has_dirty_documents()
        {
            self.overlay = Overlay::None;
            return;
        }
        if self.git.context.as_deref() == Some(self.workspace_directory()) {
            self.git.start(Some((action, operation)));
        }
        self.overlay = Overlay::None;
    }

    fn git_has_dirty_documents(&mut self) -> bool {
        let dirty = self.tabs.iter().any(|tab| tab.is_dirty());
        if dirty {
            self.git.set_notice(Some(Message::new("git-save-first")));
        }
        dirty
    }

    fn show_git_output(&mut self, title: &'static str, text: String) {
        self.git.last_output = Some(LastOutput::Command(title, text.clone()));
        if matches!(self.overlay, Overlay::None) {
            let text = if text.trim().is_empty() {
                self.language().text("git-empty-output").into_owned()
            } else {
                text
            };
            self.overlay = Overlay::Git(Box::new(GitDialog::Output {
                title,
                text,
                top: 0,
                left: 0,
            }));
        }
    }

    fn show_github_setup(&mut self) {
        self.git.last_output = Some(LastOutput::GithubSetup);
        if matches!(self.overlay, Overlay::None) {
            self.overlay = Overlay::Git(Box::new(GitDialog::GithubSetup { feedback: None }));
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/app/source_control/github_setup.rs"]
mod tests;
