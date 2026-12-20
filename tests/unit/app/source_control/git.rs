//! Exercises source-control commands against a temporary local repository.
//!
//! Path and staging cases verify that an operation affects the intended
//! index entry and that parsing preserves each path's boundaries.

use std::{collections::HashMap, fmt::Write as _, io::Write as _};

use tempfile::tempdir;

use super::*;

fn inspect(directory: &Path) -> Result<Option<Repository>, String> {
    read_status(directory)?
        .map(|(root, files)| read_repository(root, files, None))
        .transpose()
}

fn text_output(root: &Path, operation: Operation) -> Result<String, CommandError> {
    match execute(root, operation)? {
        OperationOutput::Text(text) => Ok(text),
        _ => panic!("expected text output"),
    }
}

fn comparison_output(root: &Path, operation: Operation) -> Result<GitComparison, CommandError> {
    match execute(root, operation)? {
        OperationOutput::Comparison(comparison) => Ok(*comparison),
        _ => panic!("expected comparison output"),
    }
}

#[test]
fn renames_a_local_branch_and_deletes_its_configured_remote_ref()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempdir()?;
    let root = directory.path().join("project");
    let remote = directory.path().join("remote.git");
    std::fs::create_dir(&root)?;
    git_text(&root, ["init", "--initial-branch=main"])?;
    git_text(
        &root,
        [
            "-c",
            "user.name=Flower Test",
            "-c",
            "user.email=flower-test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-m",
            "Initial commit",
        ],
    )?;
    git_text(
        &root,
        [OsStr::new("init"), OsStr::new("--bare"), remote.as_os_str()],
    )?;
    git_text(
        &root,
        [
            OsStr::new("remote"),
            OsStr::new("add"),
            OsStr::new("origin"),
            remote.as_os_str(),
        ],
    )?;
    git_text(&root, ["push", "origin", "main"])?;
    git_text(&root, ["switch", "-c", "review"])?;
    git_text(
        &root,
        [
            "push",
            "--set-upstream",
            "origin",
            "review:review-on-server",
        ],
    )?;

    let before = branches::target(&root, "review")?;
    execute(
        &root,
        Operation::RenameBranch {
            target: before,
            name: "renamed".into(),
        },
    )?;
    assert_eq!(current_branch(&root)?, "renamed");
    let target = branches::target(&root, "renamed")?;
    assert_eq!(
        target
            .remote
            .as_ref()
            .expect("the upstream is preserved")
            .reference,
        "refs/heads/review-on-server"
    );

    // The local branch must survive if server policy rejects the deletion.
    git_text(&remote, ["config", "receive.denyDeletes", "true"])?;
    assert!(execute(&root, Operation::DeleteBranch(target.clone())).is_err());
    assert!(git_text(&root, ["show-ref", "--verify", "refs/heads/renamed"]).is_ok());
    assert!(!git_text(&remote, ["branch", "--list", "review-on-server"])?.is_empty());

    git_text(&remote, ["config", "receive.denyDeletes", "false"])?;
    git_text(&root, ["switch", "renamed"])?;
    execute(&root, Operation::DeleteBranch(target))?;
    assert_eq!(current_branch(&root)?, "main");
    assert!(git_text(&root, ["branch", "--list", "renamed"])?.is_empty());
    assert!(git_text(&remote, ["branch", "--list", "review-on-server"])?.is_empty());
    assert!(git_text(&remote, ["show-ref", "--verify", "refs/heads/main"]).is_ok());
    Ok(())
}

#[test]
fn keeps_a_branch_whose_commits_would_be_lost() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempdir()?;
    let root = directory.path();
    git_text(root, ["init", "--initial-branch=main"])?;
    git_text(root, ["config", "user.name", "Flower Test"])?;
    git_text(
        root,
        ["config", "user.email", "flower-test@example.invalid"],
    )?;
    git_text(root, ["config", "commit.gpgsign", "false"])?;
    git_text(root, ["commit", "--allow-empty", "-m", "Initial commit"])?;
    git_text(root, ["switch", "-c", "local-work"])?;
    git_text(root, ["commit", "--allow-empty", "-m", "Unmerged work"])?;
    let branch = branches::target(root, "local-work")?;
    assert!(execute(root, Operation::DeleteBranch(branch)).is_err());
    assert_eq!(current_branch(root)?, "local-work");
    assert_eq!(
        git_text(root, ["log", "-1", "--format=%s"])?,
        "Unmerged work"
    );
    Ok(())
}

#[test]
fn stages_literal_paths_and_commits_only_the_index() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempdir()?;
    let root = directory.path();
    git_text(root, ["init", "--initial-branch=main"])?;
    git_text(root, ["config", "user.name", "Flower Test"])?;
    git_text(
        root,
        ["config", "user.email", "flower-test@example.invalid"],
    )?;
    git_text(root, ["config", "commit.gpgsign", "false"])?;
    std::fs::write(root.join("a[1] file.txt"), "one\n")?;
    std::fs::write(root.join("a1 file.txt"), "two\n")?;

    let repo = inspect(root)?.expect("repository exists");
    assert_eq!(repo.branch.as_deref(), Some("main"));
    assert!(repo.history.rows.is_empty());
    assert!(!repo.upstream);
    execute(root, Operation::Stage("a[1] file.txt".into()))?;
    let staged = comparison_output(
        root,
        Operation::CompareWorktreeFile {
            path: "a[1] file.txt".into(),
            status: 'A',
            untracked: false,
        },
    )?;
    assert!(matches!(&staged.source, ComparisonSource::WorkingTree));
    assert!(staged.rows.iter().all(|row| row[0].is_none()));
    assert!(staged.rows.iter().any(|row| {
        row[1]
            .as_ref()
            .is_some_and(|line| line.text == "one" && line.changed)
    }));
    let untracked = comparison_output(
        root,
        Operation::CompareWorktreeFile {
            path: "a1 file.txt".into(),
            status: 'U',
            untracked: true,
        },
    )?;
    assert!(untracked.rows.iter().all(|row| row[0].is_none()));
    assert!(untracked.rows.iter().any(|row| {
        row[1]
            .as_ref()
            .is_some_and(|line| line.text == "two" && line.changed)
    }));
    let repo = inspect(root)?.expect("repository exists");
    assert_eq!(
        repo.files.iter().filter(|change| change.staged()).count(),
        1
    );
    execute(root, Operation::Unstage("a[1] file.txt".into()))?;
    assert!(
        !inspect(root)?
            .expect("repository exists")
            .files
            .iter()
            .any(Change::staged)
    );
    execute(root, Operation::Stage("a[1] file.txt".into()))?;
    execute(root, Operation::Commit("First commit".into()))?;
    let repo = inspect(root)?.expect("repository exists");
    assert_eq!(repo.files.len(), 1);
    assert_eq!(repo.files[0].path, "a1 file.txt");
    let commit = &repo.history.rows[0].commit;
    assert_eq!(commit.summary, "First commit");
    assert_eq!(commit.author, "Flower Test");
    assert!(!commit.merge);
    let details = text_output(root, Operation::ShowCommit(commit.hash.clone()))?;
    assert!(details.starts_with("First commit\n"));
    assert!(details.lines().any(|line| line == "main"));
    assert!(!details.contains(&commit.hash));
    assert!(details.contains("+one"));

    std::fs::write(root.join("a[1] file.txt"), "staged\n")?;
    execute(root, Operation::Stage("a[1] file.txt".into()))?;
    std::fs::write(root.join("a[1] file.txt"), "working tree\n")?;
    let staged_and_unstaged = comparison_output(
        root,
        Operation::CompareWorktreeFile {
            path: "a[1] file.txt".into(),
            status: 'M',
            untracked: false,
        },
    )?;
    assert!(
        staged_and_unstaged
            .rows
            .iter()
            .filter_map(|row| row[0].as_ref())
            .any(|line| line.text == "one")
    );
    assert!(
        staged_and_unstaged
            .rows
            .iter()
            .filter_map(|row| row[1].as_ref())
            .any(|line| line.text == "working tree")
    );
    assert!(
        !staged_and_unstaged
            .rows
            .iter()
            .flat_map(|row| row.iter().flatten())
            .any(|line| line.text == "staged")
    );

    execute(root, Operation::CreateBranch("example".into()))?;
    assert_eq!(
        inspect(root)?.expect("repository exists").branch.as_deref(),
        Some("example")
    );
    execute(root, Operation::SwitchBranch("main".into()))?;
    assert_eq!(
        inspect(root)?.expect("repository exists").branch.as_deref(),
        Some("main")
    );
    Ok(())
}

#[test]
fn reads_staged_and_unmerged_status_without_splitting_paths() {
    let files = parse_status(b"MM src/a file.rs\0UU src/b\nfile.rs\0?? new.rs\0AA conflict.rs\0");
    assert_eq!(files.len(), 4);
    assert_eq!(files[1].path, "src/b\nfile.rs");
    assert!(files[0].staged());
    assert!(files[1..].iter().all(|file| !file.staged()));
}

#[test]
fn loads_all_reachable_commits_and_reuses_unchanged_history()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempdir()?;
    let root = directory.path();
    git_text(root, ["init", "--initial-branch=main"])?;
    let mut input = String::new();
    for index in 1..=55 {
        let subject = format!("History {index:02}");
        write!(
            input,
            "commit refs/heads/main\nmark :{index}\n\
             committer Flower Test <test@example.invalid> 1700000000 +0230\n\
             data {}\n{subject}\n\n",
            subject.len()
        )?;
    }
    for (reference, subject) in [
        ("refs/remotes/origin/review", "Fetched branch"),
        ("refs/heads/archive", "Tagged commit"),
        ("refs/heads/checkout", "Detached commit"),
    ] {
        write!(
            input,
            "commit {reference}\n\
             committer Flower Test <test@example.invalid> 1700000000 +0230\n\
             data {}\n{subject}\nfrom :1\n\n",
            subject.len()
        )?;
    }
    let mut process = git_command(root)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()?;
    process
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(input.as_bytes())?;
    assert!(process.wait()?.success());
    git_text(
        root,
        [
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/review",
        ],
    )?;
    git_text(root, ["tag", "release", "archive"])?;
    git_text(root, ["switch", "--detach", "checkout"])?;
    git_text(root, ["branch", "-D", "archive", "checkout"])?;

    let repo = inspect(root)?.expect("repository exists");
    let commits: HashMap<_, _> = repo
        .history
        .rows
        .iter()
        .map(|row| (row.commit.summary.as_str(), &row.commit))
        .collect();
    assert_eq!(commits.len(), 58);
    assert!(commits.contains_key("History 01"));
    assert_eq!(
        commits["Fetched branch"].author_date,
        "2023-11-15 00:43:20 +0230"
    );
    assert!(commits.contains_key("Tagged commit"));
    assert!(commits.contains_key("Detached commit"));

    let unchanged = read_repository(root.to_path_buf(), Vec::new(), Some(&repo.history))?;
    assert!(Arc::ptr_eq(&repo.history, &unchanged.history));
    git_text(root, ["branch", "retained", "HEAD"])?;
    let changed = read_repository(root.to_path_buf(), Vec::new(), Some(&repo.history))?;
    assert!(!Arc::ptr_eq(&repo.history, &changed.history));
    assert!(changed.branches.iter().any(|branch| branch == "retained"));
    Ok(())
}

#[test]
fn keeps_merge_rails_distinct_when_history_exceeds_the_gutter()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempdir()?;
    let root = directory.path();
    git_text(root, ["init", "--initial-branch=main"])?;
    git_text(root, ["config", "user.name", "Flower Test"])?;
    git_text(
        root,
        ["config", "user.email", "flower-test@example.invalid"],
    )?;
    git_text(root, ["config", "commit.gpgsign", "false"])?;
    git_text(root, ["commit", "--allow-empty", "-m", "Common base"])?;
    let base = git_text(root, ["rev-parse", "HEAD"])?;
    let tree = git_text(root, ["rev-parse", "HEAD^{tree}"])?;

    let parents = (0..7)
        .map(|index| {
            let subject = format!("Parent {index}");
            git_text(root, ["commit-tree", &tree, "-p", &base, "-m", &subject])
        })
        .collect::<Result<Vec<_>, _>>()?;
    let merge_args = ["commit-tree", tree.as_str(), "-m", "Merge seven parents"]
        .into_iter()
        .chain(parents.iter().flat_map(|parent| ["-p", parent.as_str()]));
    let merge = git_text(root, merge_args)?;
    git_text(root, ["update-ref", "refs/heads/main", &merge])?;

    let repo = inspect(root)?.expect("repository exists");
    let history = &repo.history;
    let merge = &history.rows[0];
    assert_eq!(merge.graph[0].symbol, '◉');
    assert_eq!(merge.graph[2].symbol, '┬');
    assert!(merge.clipped);
    assert_eq!(merge.graph.len(), usize::from(HISTORY_GRAPH_COLUMNS));
    let colors: std::collections::HashSet<_> =
        merge.graph.iter().filter_map(|cell| cell.below).collect();
    assert_eq!(colors.len(), 6);

    for (lane, parent) in parents.iter().enumerate() {
        let row = history
            .rows
            .iter()
            .find(|row| row.commit.hash == *parent)
            .expect("parent commit");
        assert_eq!(
            row.node_column,
            lane * 2,
            "a parent keeps its original lane"
        );
        if let Some(cell) = merge.graph.get(row.node_column) {
            assert_eq!(cell.below, Some(row.node_color));
        } else {
            assert!(row.clipped);
        }
    }
    let base = history.rows.last().expect("common base");
    assert_eq!(base.node_column, 0);
    assert_eq!(base.node_color, merge.node_color);
    assert_eq!(base.graph[0].below, None);
    Ok(())
}

#[test]
fn marks_commits_missing_from_the_upstream_until_they_are_pushed()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempdir()?;
    let root = directory.path();
    let remote = directory.path().join("origin.git");
    let remote = remote.to_string_lossy().into_owned();
    git_text(root, ["init", "--initial-branch=main"])?;
    git_text(root, ["config", "user.name", "Flower Test"])?;
    git_text(
        root,
        ["config", "user.email", "flower-test@example.invalid"],
    )?;
    git_text(root, ["config", "commit.gpgsign", "false"])?;
    git_text(root, ["commit", "--allow-empty", "-m", "Published"])?;
    git_text(root, ["init", "--bare", remote.as_str()])?;
    git_text(root, ["remote", "add", "origin", remote.as_str()])?;
    git_text(root, ["push", "--set-upstream", "origin", "main"])?;

    let synchronized = inspect(root)?.expect("repository exists");
    assert!(synchronized.upstream);
    assert!(!synchronized.history.has_pending_push());
    assert!(!synchronized.history.rows[0].commit.pending_push);

    git_text(root, ["commit", "--allow-empty", "-m", "Not published"])?;
    let ahead = inspect(root)?.expect("repository exists");
    assert!(ahead.history.has_pending_push());
    assert!(ahead.history.rows[0].commit.pending_push);
    assert!(!ahead.history.rows[1].commit.pending_push);

    execute(root, Operation::Push)?;
    let pushed = inspect(root)?.expect("repository exists");
    assert!(!pushed.history.has_pending_push());
    assert!(
        pushed
            .history
            .rows
            .iter()
            .all(|row| !row.commit.pending_push)
    );
    Ok(())
}

#[test]
fn reads_full_commit_messages_and_first_parent_statistics() -> Result<(), Box<dyn std::error::Error>>
{
    let directory = tempdir()?;
    let root = directory.path();
    git_text(root, ["init", "--initial-branch=main"])?;
    git_text(root, ["config", "user.name", "Flower Test"])?;
    git_text(root, ["config", "user.email", "test@example.invalid"])?;
    git_text(root, ["config", "commit.gpgsign", "false"])?;
    std::fs::write(root.join("before.txt"), "first\nsecond\n")?;
    git_text(root, ["add", "--all"])?;
    git_text(root, ["commit", "-m", "Root"])?;
    let stats = read_commit_details(root, "HEAD")?;
    assert_eq!((stats.files, stats.insertions, stats.deletions), (1, 2, 0));

    git_text(root, ["switch", "-c", "feature"])?;
    git_text(root, ["mv", "before.txt", "after.txt"])?;
    std::fs::write(root.join("binary"), [0, 1, 2])?;
    git_text(root, ["add", "--all"])?;
    git_text(
        root,
        ["commit", "-m", "Rename", "-m", "First line\nSecond line"],
    )?;
    let stats = read_commit_details(root, "HEAD")?;
    assert_eq!(stats.message, "Rename\n\nFirst line\nSecond line");
    assert_eq!((stats.files, stats.insertions, stats.deletions), (2, 0, 0));

    git_text(root, ["switch", "main"])?;
    std::fs::write(root.join("main-only.txt"), "main\n")?;
    git_text(root, ["add", "--all"])?;
    git_text(root, ["commit", "-m", "Main-only change"])?;
    git_text(root, ["merge", "--no-ff", "-m", "Merge feature", "feature"])?;
    let stats = read_commit_details(root, "HEAD")?;
    assert_eq!((stats.files, stats.insertions, stats.deletions), (2, 0, 0));
    git_text(root, ["commit", "--allow-empty", "-m", "Empty"])?;
    let stats = read_commit_details(root, "HEAD")?;
    assert_eq!((stats.files, stats.insertions, stats.deletions), (0, 0, 0));
    Ok(())
}
