//! Exercises source-control commands against a temporary local repository.

use tempfile::tempdir;

use super::*;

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
    assert!(repo.commits.is_empty());
    assert!(!repo.upstream);
    execute(root, Operation::Stage("a[1] file.txt".into()))?;
    assert!(
        execute(
            root,
            Operation::Diff {
                path: "a[1] file.txt".into(),
                untracked: false
            }
        )?
        .contains("+one")
    );
    assert!(
        execute(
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
    assert!(repo.commits[0].summary.ends_with("First commit"));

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
    assert_eq!(
        divergence(b"## main...origin/main [ahead 3, behind 2]"),
        (3, 2)
    );
    assert_eq!(divergence(b"## main...origin/main [gone]"), (0, 0));
}
