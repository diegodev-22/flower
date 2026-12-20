# Contributing to Flower

Write code, comments, documentation, and commit messages in English.

## Branching workflow

Flower uses [Gitflow](https://www.atlassian.com/git/tutorials/comparing-workflows/gitflow-workflow).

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

Squash a feature pull request into `develop` when it represents a single
logical change. Use a merge commit for larger pull requests with a series of
focused commits so the individual changes remain visible in `develop`.
Preserve ancestry with merge commits for release and hotfix branches. Tag the
resulting release commit on `main` as `vX.Y.Z`.

## Commit messages

Follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/):
`<type>[optional scope]: <summary>`. Put the scope in parentheses when you
include one, and use an imperative summary.

Split substantial work into focused commits grouped by responsibility. Each
commit should be reviewable on its own, with code and tests for the same
behavior grouped together where practical.

```text
feat(editor): open a file from the command line
fix(terminal): restore the terminal when initialization fails
docs: clarify Windows setup
```

When merging a pull request, end the resulting commit title with the actual
pull request number in parentheses, for example
`feat(editor): open a file from the command line (#42)`.
This applies to both squash commits and merge commits.

## Changelog

Record notable changes in [`CHANGELOG.md`](CHANGELOG.md) under `Unreleased`.
Write for users and group entries under `Added`, `Changed`, `Deprecated`,
`Removed`, `Fixed`, or `Security` as applicable. Omit empty categories.

When preparing a release, move the entries to a new version section below
`Unreleased`, use the release date in `YYYY-MM-DD` format, and update the
links to compare release tags. Link the first release to its tag or release
page.

## Finding the code

Flower is one Cargo application crate. See the
[architecture guide](docs/development/architecture.md) for its module map,
application flow, and testing approach.

Unit tests live in [`tests/unit/`](tests/unit/) and are linked with `#[path]`
from the modules they cover. Workbench tests in [`tests/unit/app/`](tests/unit/app/)
use the same commands, events, and layout as the real terminal with Ratatui's
in-memory backend.

## Interface translations

Follow the [Project Fluent syntax guide](https://projectfluent.org/fluent/guide/).
Use stable English message IDs in the Fluent catalogs under `locales/`, and add
or update the corresponding messages in both `en-US` and `es-ES`. Format
runtime values through Fluent variables rather than joining translated
sentence fragments. English is the fallback locale.

## Local checks

Run these checks before opening a pull request. GitHub Actions runs them on
Linux and Windows for pull requests and pushes to `main` and `develop`.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Keep `Cargo.lock` committed so CI and contributors resolve the same dependency
versions.
