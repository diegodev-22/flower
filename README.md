# Noria

[![Rust 2024](https://img.shields.io/badge/Rust-2024-9A3412?style=flat-square&logo=rust&logoColor=white)](https://doc.rust-lang.org/edition-guide/rust-2024/index.html)
[![Ratatui](https://img.shields.io/badge/Ratatui-7E22CE?style=flat-square)](https://ratatui.rs/)
[![Crossterm](https://img.shields.io/badge/Crossterm-0F766E?style=flat-square)](https://docs.rs/crossterm/)
[![Windows Terminal](https://img.shields.io/badge/Windows%20Terminal-1D4ED8?style=flat-square)](https://learn.microsoft.com/windows/terminal/)

Noria is an early-stage code editor written in Rust for Windows Terminal.
The workbench has a project explorer, a tabbed editor, integrated terminals,
and a Git source control panel.

See the [changelog](CHANGELOG.md) for notable changes.

## Getting started

On Windows, install [Rust via rustup](https://rustup.rs/) and the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/)
with the **Desktop development with C++** workload, including the Windows SDK.
The repository's `rust-toolchain.toml` specifies the toolchain and components.

```powershell
git clone https://github.com/diegodev-22/noria.git
Set-Location noria
git switch develop
rustup toolchain install
cargo run --locked
```

The Cargo package is `noria-editor`, and the executable is `noria.exe` on Windows.
Pass a folder or file after `--` to open it at startup:

```powershell
cargo run --locked -- .
cargo run --locked -- src/main.rs
```

When started without a path, Noria reopens the last project with its editor
tabs, expanded folders, split views, and open panels. It saves the layout
periodically and when you quit. Files are reopened from disk; a restored
integrated terminal panel starts a fresh shell. If there is no remembered
project, Noria can reopen standalone editor tabs instead.

If another Noria instance is running, a new instance starts empty and leaves
the remembered session alone. You can still pass an explicit folder or file.
Opening an individual file at startup leaves the remembered project unchanged.
If a saved project is unavailable, open another from the File menu.

## Editor controls

| Shortcut | Action |
| --- | --- |
| `F10` | Open the menu bar. Use `Left` / `Right` to switch menus, `Up` / `Down` to select an item, and `Enter` to open it. |
| `Ctrl+O` / `Ctrl+Shift+O` | Open a file / folder. Enter an absolute path or a path relative to the workspace (or launch directory). |
| `Ctrl+B` in the path dialog | Browse for a file or folder using the native picker. |
| `Ctrl+S` / `Ctrl+Shift+S` | Save the active file / all modified files. |
| `Ctrl+W` / `Ctrl+Shift+F4` | Close the active tab / all tabs. Confirm first if the tabs being closed have unsaved changes. |
| `F6` | Cycle focus through the explorer, editor, and any open panels. |
| `F7` / `F8` | Switch to the previous / next tab. |
| `F5` | Refresh the explorer and the active file. |
| `Ctrl+A` | Select all text in the editor or path field. |
| `Shift+Arrows` | Extend the selection by character or line. |
| `Ctrl+Shift+Left` / `Ctrl+Shift+Right` | Extend the selection by word. |
| `Ctrl+Shift+Up` / `Ctrl+Shift+Down` | Extend the editor selection one line at a time, keeping the intended column. |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste text using the system clipboard. In the explorer, `Ctrl+C` copies the selected item's path. |
| `Ctrl+Q` | Quit; confirm first if there are unsaved changes. |

In supported source files, typing `(`, `[`, `{`, `'`, `"`, or a backtick
inserts its matching closing character. Type a closing character to move past
an existing match; press `Backspace` between an empty pair to remove both.

In the explorer, use `Up` and `Down` to select, `Right` and `Left` to expand or
collapse folders, and `Enter` to open the highlighted item. In the editor, use
the arrow keys, `Home`, `End`, `Page Up`, and `Page Down` to move the cursor.
You can also click menu commands, files, folders, and tabs, click the editor
to position the cursor, Shift-click to extend a selection, and scroll either
pane with the mouse wheel or by dragging its scrollbar. Click the `×` on the
active tab or hover over another tab to close it. To close every tab with the
mouse, choose **File > Close All Tabs**.
Select `◫` at the editor's upper-right to split it side by side. Click either
view to focus it, then open or select a file for that view. Drag the divider to
resize the views, and select `×` to close the secondary view.

For Markdown files up to 512 KiB, select `⌕` or press `F9` to toggle
between the source and the formatted preview. Use **File > Preview to Side**,
the arrow beside `⌕`, or `Shift+F9` to see both at once. The preview
follows unsaved edits and supports headings, lists, task lists, tables, and code
blocks. Links are shown as text, images as their descriptions, and HTML as
literal source.

The bottom bar shows the active file's path or, with no files open, the project
folder.

The explorer uses compact vertical guides and folder icons to show the project
tree. Folder icons follow the selected workbench border color. Use `>` to
identify collapsed folders and `v` to identify expanded ones.
The editor shows one subtle guide per indentation level, using the indentation
style detected when the file is loaded.

Drag the divider between the explorer and editor to resize them. For long
names in the explorer or unwrapped lines in the editor, drag the horizontal
scrollbar or use `Shift` with the mouse wheel.

### Windows Terminal shortcut conflicts

Windows Terminal captures `Ctrl+Shift+Up` and `Ctrl+Shift+Down` for scrolling,
and `Ctrl+V` for terminal paste. To pass these shortcuts to Noria, append the
entries below to the `keybindings` array in Windows Terminal's `settings.json`.
Keep your other bindings. You can still scroll with the mouse and paste through
Windows Terminal with `Ctrl+Shift+V` if that binding is enabled.

```json
{
  "keybindings": [
    { "keys": "ctrl+shift+up", "id": null },
    { "keys": "ctrl+shift+down", "id": null },
    { "keys": "ctrl+v", "id": null }
  ]
}
```

See [Unbind keys in Windows Terminal](https://learn.microsoft.com/windows/terminal/customize-settings/actions#unbind-keys-disable-keybindings).

The status bar shows the active file's syntax next to its cursor position.
Noria detects syntax from the filename, extension, or a recognized first line.
It highlights languages and formats such as Rust, Python, JavaScript,
TypeScript, HTML, TOML, and Dockerfiles. Large files keep their syntax label
but skip highlighting. Unknown formats appear as plain text. When no file is
open, Noria can infer project languages from manifests or source filenames at
the project root. The editor currently opens UTF-8 text files up to 8 MiB.

The explorer and active file check for external changes while Noria is open.
Clean buffers reload automatically. A tab marked `!` has an external change
or an unavailable file. Noria keeps unsaved edits in memory and refuses to
overwrite the changed file.

### Code completion

Noria starts a local language server on demand. Press `Ctrl+Space` or `F4` to
request suggestions. You can also get suggestions after a short pause while
typing. Use `↑` and `↓` to select a suggestion, `Tab` to insert it, and `Esc`
to cancel. `Enter` accepts manually requested suggestions.

For JavaScript and TypeScript, install [Node.js](https://nodejs.org/) and run
`npm install -g typescript@5 typescript-language-server`. Noria prefers the
project's TypeScript installation when it contains `tsserver.js`; otherwise
it uses the installed TypeScript 5 classic server. It selects the nearest
`tsconfig.json` or `jsconfig.json`, with `package.json` as a fallback. The `if`,
`for`, and `const` templates also work without Node.

For Python, run `npm install -g pyright`. Noria recognizes common Python
project markers and uses `.venv` or `venv` at the project root when present.

| Language | Local server setup |
| --- | --- |
| C and C++ | Install [clangd](https://clangd.llvm.org/installation) on `PATH`. Provide `compile_commands.json` or `compile_flags.txt` for accurate project flags. `.h` files use the C++ language ID; clangd can infer their compile flags from the project. |
| Java | Extract [Eclipse JDT LS](https://download.eclipse.org/jdtls/milestones/?d) and point `JDTLS_HOME` at the extracted folder. Set `JAVA_HOME` to a JDK compatible with that JDT LS release (JDK 25 for current releases). Noria detects Maven and Gradle project files. |
| C# | Install the compatible [.NET SDK](https://dotnet.microsoft.com/download) and run `dotnet tool install -g csharp-ls`. For .NET 10, use `dotnet tool install -g csharp-ls --version 0.21.0`. Open a file within a `.sln`, `.slnx`, or `.csproj` project. |

Noria runs one server at a time and reuses it for files in the same project
and server family. The first request can take longer while the server indexes
the project. The editor remains responsive during that work.

`Enter` preserves indentation and adds a level after an opening brace in
brace-delimited languages or a Python block header ending in `:`. `Tab`
inserts four spaces on space-indented lines when a completion is not selected.
These editing aids are available without a language server.

#### Rust

Type `if`, `for`, or `const` and press `Tab` to insert the offered template.
Noria selects the first placeholder for editing. These templates work even in
a standalone Rust file without Cargo or rust-analyzer.

Install the local language server and standard library sources for the Rust
toolchain used by your Cargo project:

```powershell
rustup component add rust-analyzer rust-src
```

Open a `.rs` file in a Cargo project and press `Ctrl+Space` or `F4`.
Use `↑` and `↓` to select a suggestion, `Tab` to insert
it, and `Esc` to cancel. `Enter` accepts manually requested suggestions;
while automatic suggestions are visible, it still inserts a new line.
Suggestions use the current unsaved buffer. In Cargo projects, Noria requests
them automatically after a short pause when you type an identifier prefix,
`.` or `::`. The first request starts rust-analyzer and may take longer while
it loads the project. Noria's completion client does not use a paid service
or send source text to a cloud API.

Completion is available for files up to 1 MiB. Noria disables build-script
analysis, procedural macros, and check-on-save for this session to keep it
lightweight; suggestions that depend on generated code may be incomplete.

## Integrated terminal

Use **Terminal > New Terminal** to open PowerShell below the editor, in the
current project or the active file's folder. **Split Terminal** opens a second
shell beside the selected one. Use the list on the right to switch sessions
and `×` to close one. Closing a terminal stops its processes; hiding the panel
with **Show or Hide Terminal** or `` Ctrl+` `` leaves them running. Drag the
shared divider between the editor and terminal (either border row) to resize
both; hover over it to see `↕`. `Ctrl+Shift+V` pastes into the focused shell,
while `Ctrl+C` reaches the shell as an interrupt.

## Git and GitHub

Beside editor line numbers and in the vertical scrollbar, solid green bars
mark added lines and solid yellow bars mark modified lines. Yellow takes
priority if both kinds map to one scrollbar cell. Marks compare the open text
to the last Git commit, including staged and unsaved changes. New Git files
show green bars.

The explorer shows modified files in amber (`M`), new files in green (`U`
for untracked and `A` for staged additions), and conflicts in red (`!`).
Folders with changes show a colored dot even when collapsed. The colors
update from Git even with the source control panel closed.

With [Git](https://git-scm.com/downloads) on `PATH`, select **Git / GitHub >
Show or Hide Source Control**. The panel discovers the repository containing
the open project or active file. Drag the shared divider between the explorer
and Git (either border row) to resize both; hover over it to see `↕`. In the
top-right corner, use `↻` to refresh, `↗` / `↘` to expand or restore, and `×`
to hide the panel. The current branch is shown at the bottom; click it to
switch branches. When changes and history overflow the panel, use the mouse
wheel or drag the scrollbar on the right.

Click a changed file for its diff, `+` to stage it, or `−` to unstage it.
Type a commit message and select **Commit** to commit the staged changes.
**History** shows a compact graph of local branches, with a ring for merge
commits and the author next to the title when space allows. Select a title
to read the full commit and its branch names. The menu also offers
branch creation, fetch, pull, push, publish, and sync. Pull and sync use fast-forward
updates only; sync pushes after a successful pull. Publish lets you choose one
of the repository's configured remotes.

Use the chevron above the Explorer's vertical scrollbar to collapse the
Explorer and Git / GitHub together. Click the chevron in the slim sidebar to
restore both panels on the same side.

The account and pull request commands require [GitHub CLI](https://cli.github.com/)
on `PATH`. If it is missing, Noria shows a two-step setup guide with separate
copy buttons for installing GitHub CLI and signing in.
Sign in from the Git / GitHub menu, then use **GitHub Account** to
check the active account. The repository and pull request actions open in the
browser. Git uses its own credentials unless you choose **Use GitHub CLI
Credentials for Git**.

## Settings

- **General** lets you choose the interface language, the border color for
  panes, menus and dialogs, and whether Explorer and Git / GitHub appear on the
  left or the right. Use `↑` / `↓`
  to choose a setting and `←` / `→` to change it, or click the on-screen
  arrows. Press `Enter` or select **Apply** to save the choices. **Theme Color**
  is currently set to **System**, which inherits the terminal's background,
  including any transparency configured there.
- **Keyboard Shortcuts** groups commands by task. Scroll with the arrow keys,
  `Page Up` / `Page Down`, the mouse wheel, or the scrollbar. Press `Esc` to close.
- **Editing** lets you toggle visual line wrapping, line numbers, indentation
  guides, and automatic pairing of brackets and quotes in source files. Use
  `↑` / `↓` to choose an option and `←` / `→` or `Space` to change its state,
  or click the state selector on the right. Select **Apply** or press `Enter` to
  save. All options are enabled by default.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for the branching workflow, commit
conventions, and local checks.

## License

Licensed under either the [MIT License](LICENSE-MIT) or the
[Apache License, Version 2.0](LICENSE-APACHE), at your option.

The bundled syntax definitions are provided by [two-face](https://crates.io/crates/two-face);
see its [syntax and theme acknowledgements](https://codeberg.org/CosmicHarper/two-face/src/branch/main/generated/acknowledgements_full.md)
for the embedded assets' individual licenses.
