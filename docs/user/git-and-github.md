# Git and GitHub

Install [Git](https://git-scm.com/downloads) and make it available on `PATH` to
use source control. Open **Git / GitHub > Show or Hide Source Control** to show
the panel for the repository containing the project or active file.

The Explorer marks changed files and folders. The Git panel lets you review
changes and diffs, stage or unstage files, enter a commit message, inspect
history, and manage branches. It also provides fetch, pull, push, publish, and
sync actions. Pull and sync use fast-forward updates only; sync pushes after a
successful pull.

The Git history includes all commits available locally from the current
checkout, local branches, fetched remote branches, and tags. Use **Fetch** to
update remote-tracking branches. A shallow clone can only show the commits it
has downloaded.

The Git history can show changed files for a commit. Open a file to compare it
with the current version in side-by-side editor views.

## GitHub integration

Install [GitHub CLI](https://cli.github.com/) and sign in to enable account and
pull-request actions. Repository and pull-request actions open in the browser.
Git uses its own credential configuration unless **Use GitHub CLI Credentials
for Git** is selected.

Noria displays a setup guide if GitHub CLI is missing. Do not put passwords,
access tokens, or other credentials in project files or documentation.

## Panel layout

Drag the divider to resize the Explorer and Git panel together. Use the
Explorer chevron to collapse both panels into a narrow rail and restore them.
**Settings > General** chooses whether they appear on the left or right.
