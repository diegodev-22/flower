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

Follow the colored rails to see how commits connect. Filled dots represent
ordinary commits and rings represent merges. Rails continue beside an expanded
commit's file list. A narrow panel marks additional lanes with an ellipsis;
drag the sidebar divider wider to see more of the graph.

When the current branch has an upstream, Flower highlights its unpushed
commits and displays a **Push** button beside **Sync**. A branch without an
upstream shows **Publish** instead. A narrow panel shows these actions as
icons; hover over an icon to see its action in the toolbar.

Click the current branch name at the bottom of the Git panel to switch branches,
or right-click it to open its branch menu. Long names keep their ending visible.
**Rename Branch** changes the local name and keeps any configured upstream.
**Delete Branch** shows the local branch and, when
configured, the remote branch that will be deleted. Click **Delete Branch** in
the confirmation dialog to proceed, or press `Enter` to cancel.

Before deleting, Flower switches to another local branch that contains the
commits being kept. If there is no suitable branch, there are unsaved editor
changes, or the remote refuses deletion, the local branch is kept. A branch
without a remote upstream is deleted locally only.

Hover over a commit to see its author and timestamp (with time zone), short
hash, full message, and counts for changed files, insertions, and deletions.
Long messages wrap; if a tooltip shows `↕`, scroll with the wheel over the
commit to read the rest. Merge statistics compare against the first parent,
and binary files count as changed files without adding to the line totals.
Expand a commit to see its changed files, then open a file for a side-by-side
comparison with the previous revision.

## GitHub integration

Install [GitHub CLI](https://cli.github.com/) and sign in to enable account and
pull-request actions. Repository and pull-request actions open in the browser.
Git uses its own credential configuration unless **Use GitHub CLI Credentials
for Git** is selected.

Flower displays a setup guide if GitHub CLI is missing. Do not put passwords,
access tokens, or other credentials in project files or documentation.

## Panel layout

Drag the divider to resize the Explorer and Git panel together. Use the
Explorer chevron to collapse both panels into a narrow rail and restore them.
**Settings > General** chooses whether they appear on the left or right.
