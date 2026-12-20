# Workbench

Flower's workbench combines the project Explorer, editor, integrated terminal,
and Git / GitHub panel.

## Projects and sessions

Pass a file or folder as the single command-line argument to open it at startup.
Without a path, Flower restores the last saved project and its tabs, expanded
folders, split views, and open panels. Restored terminal panels start fresh
shells. If another Flower instance is running, a new instance starts empty and
does not replace the remembered session.

Open files and folders from **File**, or use `Ctrl+O` and `Ctrl+Shift+O`.
The Explorer supports keyboard navigation with the arrow keys, `Home`, `End`,
`Page Up`, and `Page Down`; press `Enter` to open a file or folder. `F5`
refreshes the Explorer and active file.

Use `F6` to cycle focus between the Explorer, editor, and open panels. `F7` and
`F8` switch tabs. Panels and tabs can also be selected with the mouse.

## Linux desktop integration

Install Flower from source using the [Linux instructions](../../README.md#linux).
Use a UTF-8 locale and a terminal font or fallback font with Unicode
box-drawing and folder symbols for the panels and Explorer icons.

- Native copy and paste use Wayland data control where the compositor supports
  it, with X11 or XWayland available as a fallback. The terminal emulator's own
  paste command can also send bracketed paste to Flower.
- The **Browse** file and folder buttons use the desktop's XDG FileChooser
  portal. A session without a working portal can still open paths by typing
  them or by passing them to `flower` on the command line.
- Some emulators or terminal multiplexers intercept shortcuts or cannot
  distinguish modified keys such as `Ctrl+Shift+O`. Use the menu or rebind the
  action in **Settings > Keyboard Shortcuts** if a shortcut does not reach Flower.

## Explorer and panels

In **Settings > General**, choose whether the Explorer and Git / GitHub appear
on the left or right. Hover over the Explorer to reveal its toolbar. Use the
file and folder buttons to create an entry in the selected folder, next to the
selected file, or at the project root when no item has been selected. While
you type a name, the tree opens the destination and scrolls to the provisional
row. A new file opens in the editor after you confirm.

Right-click a file or folder to rename it or move it to the trash. Right-click
a folder and choose **New File** to create a file directly inside it. Renaming
keeps open tabs and unsaved edits attached to their new paths.

Use **Settings > General > Hide Explorer and Git / GitHub** to slide the
entire sidebar out of view. The editor uses the recovered space, and the
panels return to their previous layout when shown again. Project search can
open on its own while the sidebar is hidden.

Drag a divider to resize adjacent panels. Scroll long views with the arrow or
page keys, the mouse wheel, or the scrollbar. The Explorer shows Git status
badges even when the Git / GitHub panel is hidden.

## Integrated terminal

Choose **Terminal > New Terminal** to open a shell in the project or active
file's folder. The panel starts at about one third of the workbench height.
Drag its top divider if you want to give the shell more room. Split Terminal
opens another shell beside the selected one.
Switch sessions from the terminal list; closing a session stops its processes.
Hide the panel with **Show or Hide Terminal** or `` Ctrl+` ``; hiding it leaves
the running shells active. `Ctrl+Shift+V` pastes into the focused shell, while
`Ctrl+C` is passed to the shell.

## Run code

Use the top-level **Run** menu to run the active file or the project. Save
changes before starting. The **Run** session in the integrated terminal shows
build and program output and accepts input. **Stop Execution** keeps that
output available; **Rerun Last Command** restarts the last file or project
action without closing other terminal sessions.

**Run Active File** starts in the file's folder. Use **Run Project** for files
that depend on a project build, browser tooling, or another entry point.
Install the appropriate runtime or compiler and make it available on `PATH`
before running:

| Language | Active file | Project run, build, and tests |
| --- | --- | --- |
| Rust | `rustc`, with a working linker | `cargo run`, `cargo build`, and `cargo test` |
| JavaScript / TypeScript | Node.js; TypeScript uses the project's `tsx` if installed, or Node's native type stripping. JSX and TSX require local `tsx`. | Declared `start`, `build`, and `test` scripts using npm |
| Python | Python, preferring a nearby `.venv` or `venv` | `__main__.py` or `main.py`; tests use `unittest discover` |
| C / C++ | Clang, GCC, or MSVC in a developer environment | Build with Make or CMake; CMake tests use CTest. CMake expects a configured `build` directory. Set a project command to run a built program. |
| Java | JDK 11 or newer for single-source launch | Gradle's `run`, `build`, and `test` tasks, or Maven's `compile` and `test` goals. Set a project command to launch a Maven app. |
| C# | .NET 10 SDK or newer for file-based apps | `dotnet run` for a `.csproj`; `dotnet build` and `dotnet test` for a project or solution |

For project commands, Flower searches upward from the active file within the
open workspace. Open a source file in the intended project if the workspace
contains several projects. If the default command is unavailable or the target
is ambiguous, specify the desired action in `.flower/run.json`. For example:

```json
{
  "run": { "program": "cargo", "args": ["run", "--bin", "web-server"] },
  "test": { "program": "cargo", "args": ["test", "--workspace"] }
}
```

Each of `run`, `build`, and `test` is optional. Commands run from the directory
containing `.flower`. Use a program on `PATH`, an absolute executable path, or
a relative path beginning with `./`. List each argument separately. On Windows,
select an executable as `program`; to use a script, select its interpreter
and pass the script as an argument. Project commands run with your current user
permissions, including any scripts the build tool invokes.

## Settings

- **General** selects the interface language, workbench border color, Explorer
  side, and Light, Dark, or Terminal theme. Terminal inherits the terminal's
  default foreground, background, and ANSI color palette, so its background
  remains transparent when the terminal is transparent. Use `Up` / `Down` to
  choose a setting and `Left` / `Right` to change it. The theme previews
  immediately; press `Enter` or select **Apply** to save it. Dark is the default.
  **Auto-hide menu bar** slides the top bar away after five seconds without
  mouse activity in its area, even if the pointer stays there. Move the pointer
  along the top of the window to reveal it. Moving over an open menu or
  using its keyboard controls restarts the countdown.
- **Editing** controls visual wrapping, line numbers, indentation guides, and
  automatic delimiter pairing. Use `Up` / `Down` to select an option and
  `Left` / `Right` or `Space` to change it; select **Apply** to save.
- **Keyboard Shortcuts** lets you change bindings. Click a row or select it
  with the arrow keys and press `Enter`, then press the new combination.
  Flower saves it immediately or identifies the action and section already
  using it. A key may be shared by actions that apply in different contexts.
  Press `Esc` to cancel a capture, or use **Restore default** (`Delete`) to
  reset the selected binding. These controls stay fixed within this screen.

General, Editing, and Keyboard Shortcuts settings are shared across Flower
instances. Applying a change updates open terminal tabs and windows, and new
instances use the saved settings. Unconfirmed choices stay in their dialog.

### Discord Rich Presence

On Windows, open **Settings > General**, enable **Discord Rich Presence**,
and select **Apply**. Keep the Discord desktop app running with activity
sharing enabled. By default, Flower shows a generic activity and elapsed time.
Enable **Show file name on Discord** separately to display **Editing** followed
by the name of the active text file. Other people can see this name, but Flower
does not share project names, file paths, or contents. Without an active text
file, the status returns to **Using Flower**. Disable **Discord Rich Presence**
to stop sharing.

Other people viewing your activity can choose **View on GitHub** to open
Flower's repository. Discord hides activity buttons on your own profile.

## Default keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `F10` | Open the menu bar. Use arrows to navigate and `Enter` to activate. |
| `Esc` | Close a dialog or cancel the current selection. |
| `F5` | Refresh the Explorer and active file. |
| `F6` | Cycle focus between the Explorer, editor, and open panels. |
| `F7` / `F8` | Switch to the previous / next tab. |
| `` Ctrl+` `` | Toggle the integrated terminal panel. |
| `Ctrl+Shift+V` | Paste into the focused integrated terminal. |

**Settings > Keyboard Shortcuts** shows the active navigation and editing
bindings, including any you have customized.
