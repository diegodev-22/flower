# Contributing to Noria

Write code, comments, documentation, and commit messages in English.

## Branching workflow

Noria uses [Gitflow](https://www.atlassian.com/git/tutorials/comparing-workflows/gitflow-workflow).

| Branch | Start from | Role or merge target |
| --- | --- | --- |
| `main` | — | Holds released versions and their `vX.Y.Z` tags. |
| `develop` | — | Integrates changes for the next release. |
| `feature/<description>` | `develop` | `develop` |
| `release/<version>` | `develop` | `main` and `develop` |
| `hotfix/<description>` | `main` | `main` and `develop`, or the active release branch if one exists. |

Use pull requests for changes to `main` and `develop`. For ordinary development,
start from an up-to-date `develop`:

```powershell
git switch develop
git pull --ff-only
git switch -c feature/open-file
```

Squash feature pull requests into `develop` using a Conventional Commit as the
squash message. Preserve ancestry with merge commits for release and hotfix
branches. Tag the resulting release commit on `main` as `vX.Y.Z`.

## Commit messages

Follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/):
`<type>[optional scope]: <summary>`. Put the scope in parentheses when you
include one, and use an imperative summary.

```text
feat(editor): open a file from the command line
fix(terminal): restore the terminal when initialization fails
docs: clarify Windows setup
```

When merging a pull request, end the resulting commit title with the actual
pull request number in parentheses, for example
`feat(editor): open a file from the command line (#42)`.
This applies to both squash commits and merge commits.

## Secrets and private data

Keep passwords, access tokens, private keys, and personal or customer data
out of source code, test fixtures, documentation, and logs committed to Git.
Use a local credential store or environment variables for secrets. Tracked
configuration examples, such as `.env.example`, must use placeholders only.

Review the staged changes with `git diff --cached` before committing.
`.gitignore` matches paths; it cannot detect secrets inside tracked files or
remove them from Git history. Revoke or rotate any credential that has been
committed.

## Local checks

Run these checks before opening a pull request. GitHub Actions runs them on
Windows for pull requests and pushes to `main` and `develop`.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Keep `Cargo.lock` committed so CI and contributors resolve the same dependency
versions.
