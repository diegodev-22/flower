//! Exercises source-control commands against a temporary local repository.
//!
//! Path and staging cases verify that an operation affects the intended
//! index entry and that parsing preserves each path's boundaries.

use tempfile::tempdir;

use super::*;

fn inspect(directory: &Path) -> Result<Option<Repository>, String> {
    read_status(directory)?
        .map(|(root, files)| read_repository(root, files))
        .transpose()
}

fn text_output(root: &Path, operation: Operation) -> Result<String, CommandError> {
    match execute(root, operation)? {
        OperationOutput::Text(text) => Ok(text),
        _ => panic!("expected text output"),
    }
}

#[test]
fn stages_literal_paths_and_commits_only_the_index() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempdir()?;
    let root = directory.path();
    git_text(root, ["init", "--initial-branch=main"])?;
    git_text(root, ["config", "user.name", "Noria Test"])?;
    git_text(root, ["config", "user.email", "noria-test@example.invalid"])?;
    git_text(root, ["config", "commit.gpgsign", "false"])?;
    std::fs::write(root.join("a[1] file.txt"), "one\n")?;
    std::fs::write(root.join("a1 file.txt"), "two\n")?;

    let repo = inspect(root)?.expect("repository exists");
    assert_eq!(repo.branch.as_deref(), Some("main"));
    assert!(repo.history.is_empty());
    assert!(!repo.upstream);
    execute(root, Operation::Stage("a[1] file.txt".into()))?;
    assert!(
        text_output(
            root,
            Operation::Diff {
                path: "a[1] file.txt".into(),
                untracked: false
            }
        )?
        .contains("+one")
    );
    assert!(
        text_output(
            root,
            Operation::Diff {
                path: "a1 file.txt".into(),
                untracked: true
            }
        )?
        .contains("+two")
    );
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
    let commit = repo.history[0].commit.as_ref().expect("first commit");
    assert_eq!(commit.summary, "First commit");
    assert_eq!(commit.author, "Noria Test");
    assert!(!commit.merge);
    let details = text_output(root, Operation::ShowCommit(commit.hash.clone()))?;
    assert!(details.starts_with("First commit\n"));
    assert!(details.lines().any(|line| line == "main"));
    assert!(!details.contains(&commit.hash));
    assert!(details.contains("+one"));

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
