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

Noria is one Cargo application crate. Start in the module that owns the
behavior you want to change:

| Area | Where to start |
| --- | --- |
| Keyboard and mouse | [`src/app/input/`](src/app/input/) dispatches events. Shared actions call the same application commands. |
| Tabs, split views, and Markdown mode | [`src/app/editor_tabs.rs`](src/app/editor_tabs.rs) manages open documents and pane state. [`src/editor/`](src/editor/) owns text, undo, wrapping, and syntax. |
| Projects and reopening | [`src/app/workspace/`](src/app/workspace/) opens paths and restores sessions. [`src/settings/`](src/settings/) owns local persistence. |
| Git changes | [`src/app/source_control/`](src/app/source_control/) runs Git operations. [`src/app/line_markers.rs`](src/app/line_markers.rs) schedules editor comparisons; [`src/ui/editor/line_markers.rs`](src/ui/editor/line_markers.rs) draws them. |
| Rendering and hit testing | [`src/ui/mod.rs`](src/ui/mod.rs) lays out the workbench, [`src/ui/screen.rs`](src/ui/screen.rs) records hit targets, and the pane modules draw their contents. |
| Terminals | [`src/terminal/`](src/terminal/) owns the host terminal loop and integrated terminal processes. |
| Code completion | [`src/app/completion.rs`](src/app/completion.rs) coordinates suggestions using the adapters in [`src/lsp/`](src/lsp/). |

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
Windows for pull requests and pushes to `main` and `develop`.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Keep `Cargo.lock` committed so CI and contributors resolve the same dependency
versions.
