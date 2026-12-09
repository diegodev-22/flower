//! Renames the current local branch or deletes it and its configured upstream.
//!
//! A deletion requires another local branch that retains the commits. Remote
//! deletions use a lease so a concurrent push cannot discard unseen work.

use std::path::Path;

use super::{current_branch, git_text};

/// Identifies the local branch and remote destination named in a confirmation.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct BranchTarget {
    pub(crate) name: String,
    pub(crate) remote: Option<RemoteBranch>,
}

/// A configured remote and its full destination ref.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct RemoteBranch {
    pub(crate) name: String,
    pub(crate) reference: String,
}

/// Reads the upstream mapping even when its remote-tracking ref no longer exists.
///
/// # Errors
///
/// Returns a Git error if the repository's refs cannot be read.
pub(super) fn target(directory: &Path, name: &str) -> Result<BranchTarget, String> {
    let local_reference = format!("refs/heads/{name}");
    let tracking = git_text(
        directory,
        [
            "for-each-ref",
            "--format=%(refname)%00%(upstream:remotename)%00%(upstream:remoteref)",
            &local_reference,
        ],
    )?;
    let remote = tracking.lines().find_map(|line| {
        let (local, tracking) = line.split_once('\0')?;
        let (name, reference) = tracking.split_once('\0')?;
        (local == local_reference && !name.is_empty() && name != "." && !reference.is_empty()).then(
            || RemoteBranch {
                name: name.to_owned(),
                reference: reference.to_owned(),
            },
        )
    });
    Ok(BranchTarget {
        name: name.to_owned(),
        remote,
    })
}

/// Renames the confirmed local branch, preserving Git's upstream configuration.
///
/// # Errors
///
/// Returns an error if the current branch or its upstream changed, or if Git
/// rejects the new name.
pub(super) fn rename(
    directory: &Path,
    branch: &BranchTarget,
    name: &str,
) -> Result<String, String> {
    verify_current(directory, branch)?;
    git_text(directory, ["branch", "--move", "--", &branch.name, name])
}

/// Switches to a local branch containing the commits, then deletes the confirmed refs.
///
/// The local branch is kept if the remote rejects the deletion. If the remote
/// deletion succeeds but the local delete fails, the returned error says which
/// part completed so the user can retry safely.
///
/// # Errors
///
/// Returns an error if the branch changed, its commits cannot be retained on
/// another local branch, or Git cannot switch branches or delete either ref.
pub(super) fn delete(directory: &Path, branch: &BranchTarget) -> Result<String, String> {
    verify_current(directory, branch)?;
    let reference = format!("refs/heads/{}", branch.name);
    let tip = git_text(directory, ["rev-parse", "--verify", &reference])?;
    let candidates = git_text(
        directory,
        [
            "for-each-ref",
            "--sort=refname",
            "--format=%(refname:lstrip=2)%00%(worktreepath)",
            &format!("--contains={tip}"),
            "refs/heads/",
        ],
    )?;
    let mut alternatives = candidates
        .lines()
        .filter_map(|line| line.split_once('\0'))
        .filter_map(|(name, worktree)| {
            (name != branch.name && worktree.is_empty()).then_some(name)
        });
    let fallback = alternatives
        .next()
        .ok_or("No other available local branch contains all of this branch's commits.")?;
    let remote_tip = branch
        .remote
        .as_ref()
        .map(|remote| remote_tip(directory, remote))
        .transpose()?
        .flatten();
    if let Some(remote_tip) = &remote_tip {
        let fallback_ref = format!("refs/heads/{fallback}");
        git_text(
            directory,
            ["merge-base", "--is-ancestor", remote_tip, &fallback_ref],
        )
        .map_err(|_| "The replacement branch does not contain the remote branch's commits. Fetch and merge them before deleting.".to_owned())?;
    }

    git_text(
        directory,
        [
            "switch",
            "--no-guess",
            "--no-overwrite-ignore",
            "--",
            fallback,
        ],
    )?;
    if target(directory, &branch.name)? != *branch
        || git_text(directory, ["rev-parse", "--verify", &reference])? != tip
    {
        return Err("The branch changed while switching branches. Nothing was deleted.".to_owned());
    }
    let remote_deleted = if let (Some(remote), Some(remote_tip)) = (&branch.remote, remote_tip) {
        let lease = format!("--force-with-lease={}:{remote_tip}", remote.reference);
        let refspec = format!(":{}", remote.reference);
        git_text(
            directory,
            [
                "push",
                "--no-follow-tags",
                "--no-mirror",
                &lease,
                "--",
                &remote.name,
                &refspec,
            ],
        )?;
        true
    } else {
        false
    };

    // Keep the local ref when the server refuses deletion. The final non-force
    // delete also lets Git protect a branch checked out in another worktree.
    git_text(directory, ["branch", "--delete", "--", &branch.name]).map_err(|error| {
        if remote_deleted {
            format!("The remote branch was deleted, but the local branch was kept:\n{error}")
        } else {
            error
        }
    })
}

fn verify_current(directory: &Path, branch: &BranchTarget) -> Result<(), String> {
    if current_branch(directory)? != branch.name || target(directory, &branch.name)? != *branch {
        return Err(
            "The current branch or its upstream changed. Open the branch menu again.".into(),
        );
    }
    Ok(())
}

/// Reads the exact advertised ref without assuming the last fetch is current.
fn remote_tip(directory: &Path, remote: &RemoteBranch) -> Result<Option<String>, String> {
    if !remote.reference.starts_with("refs/heads/") {
        return Err("The configured upstream is not a remote branch.".into());
    }
    let urls = git_text(
        directory,
        ["remote", "get-url", "--push", "--all", "--", &remote.name],
    )?;
    let mut urls = urls.lines();
    let url = urls
        .next()
        .filter(|_| urls.next().is_none())
        .ok_or("Remote branch deletion requires a single push destination.")?;
    let refs = git_text(
        directory,
        ["ls-remote", "--refs", "--", url, &remote.reference],
    )
    .map_err(|_| "Could not read the branch from the configured push destination.".to_owned())?;
    Ok(refs.lines().find_map(|line| {
        let (tip, reference) = line.split_once('\t')?;
        (reference == remote.reference).then(|| tip.to_owned())
    }))
}
