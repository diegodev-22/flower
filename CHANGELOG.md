# Changelog

All notable changes to Flower will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Support building and installing Flower on Linux, with Linux checks in CI.
- Opt in to Discord Rich Presence in General settings on Windows. It shows the
  Flower icon, elapsed time, and a button to open its GitHub repository without
  sharing workspace information by default. A separate setting lets you share
  the active text file's name without its path or contents.

### Changed

- Open the integrated terminal at about one third of the workbench height by
  default, preserving manually resized panels.
- Make editor, Explorer, and terminal controls easier to see on hover.
- Keep the end of the current Git branch name visible in narrow sidebars, with
  compact Push, Sync, and Publish buttons and hover labels.
- Draw Git history with stable, color-coded rails and rounded branch turns.
  Keep the rails visible when expanding a commit to see its changed files.
- Link to Linux installation from each README and document terminal and desktop
  integration requirements.

### Fixed

- Keep Explorer folder icons the same size when folders are collapsed or expanded.
- Use the native clipboard on Linux Wayland compositors with data-control
  support, while retaining the X11 fallback.
- Keep concurrent Flower instances from replacing the saved workspace session
  on Unix.

## [1.4.0] - 2026-12-08

### Added

- Right-click the current branch in the Git panel to rename it or confirm
  deletion of the local branch and its configured remote branch.
- Add a Windows release packaging command that produces a portable ZIP and
  SHA-256 checksum without embedding local build paths in the executable.
- Highlight commits that are missing from their upstream and show the
  configured-color Push button only while commits are pending.
- Mark changed locations on the scrollbars of historical Git comparisons.
- Document the Windows performance budget and provide a repeatable benchmark
  for release size, startup, memory, idle CPU, and typing latency.
- Support `FLOWER_PROFILE_DIR` to run with separate preferences and workspace
  state, such as when benchmarking with a fresh profile.
- Check the installed editor version with `flower --version`.
- Run active source files and run, build, or test projects from the Run menu.
  Stop or rerun commands in a dedicated integrated terminal session.
- Compare working-tree changes side by side with `HEAD` in the editor, with
  aligned lines and syntax highlighting.
- Document manual source installation and safety guidance for AI-assisted
  installation in the README.
- Find text in the active editor document with `Ctrl+F`. The compact search
  shows the current match count, wraps in both directions, and can match
  case or whole words without searching the rest of the project.
- Auto-hide the top menu bar after five seconds of pointer inactivity. Move
  the pointer over the top of the workbench to reveal it with a short transition.
- Customize keyboard shortcuts in Settings, with conflict messages that name
  the existing action and its section, plus per-binding reset to defaults.
- Toggle overwrite mode in editable files with `Insert`, with an `INS`/`OVR`
  indicator in the status bar.
- Forward mouse input, including wheel scrolling, to terminal applications
  that request it, with page-key scrolling for alternate-screen apps without
  mouse support.
- Give the integrated terminal more space by default, advertise truecolor, and
  keep split sessions wide enough for interactive command-line interfaces.
- Open PNG, JPEG, WebP, GIF, BMP, and ICO files in read-only editor tabs.
  Images fit the pane, keep their aspect ratio, and show their original
  dimensions. Animated images show their first frame.
- Search project files, folders, and text from the Explorer toolbar. Use
  `Ctrl+P` for paths or `Ctrl+Shift+F` for content, and open text matches
  directly in the editor.
- Choose a Light, Dark, or Terminal theme in General settings. Terminal mode
  inherits the terminal's default colors and keeps its background transparent.
  Preview the theme before applying it across the workbench and other open
  Flower instances.
- Hover over a commit in Git / GitHub to see its author, date and time, commit
  message and short hash, and counts for changed files, insertions, and deletions.
  Long messages wrap, with mouse-wheel scrolling when they exceed the terminal height.
- Preview new files and folders in the Explorer while typing their names,
  automatically scrolling to the pending entry.
- Right-click Explorer entries to rename them, move them to the trash, or
  create a file inside a folder.
- Create files and folders from the Explorer toolbar, which appears on hover.
- Choose the left or right edge for the Explorer and Git / GitHub in the
  compact General settings form.
- Offer visual wrapping, line numbers, indentation guides, and bracket pairing
  in Editing settings, using General-style state selectors without row backgrounds.
- Mark added lines in green and modified lines in yellow with solid bars
  beside the line numbers and in the vertical scrollbar. Marks compare to the
  last Git commit and include unsaved edits and new files.
- Expand commits in the Git history to see their changed files. Open a file
  for a synchronized split comparison with syntax highlighting, red removals,
  and green additions.
- Show `Flower | Project Name` in the Windows Terminal tab and update it when
  switching projects.
- Add folder icons and tree guides to the explorer, plus indentation guides in
  the editor for clearer code and project structure.
- Color Git changes in the explorer and show badges for changed files and
  folders, even when the source control panel is hidden.
- Automatically insert and skip matching delimiters in supported source
  files, and remove an empty pair with `Backspace`.
- Add local completions for TypeScript, JavaScript, and Python. TypeScript and
  JavaScript also get built-in templates for `if`, `for`, and `const`.
- Add local completions for C, C++, Java, and C# using clangd, Eclipse JDT LS,
  and csharp-ls.
- Indent after block openers in JavaScript, TypeScript, C, C++, Java, C#,
  and Python without requiring a language server.
- Preserve indentation on Enter, indent Rust blocks automatically, and use
  four spaces for Rust indentation unless the line uses tabs.
- Offer local Rust templates for `if`, `for`, and `const` in the editor.
- Request context-aware Rust completions in Cargo projects with `Ctrl+Space` or `F4`
  using a locally installed rust-analyzer.
- Show Rust completions automatically for identifier prefixes and after `.` or
  `::` in Cargo projects, without requiring a first manual request.
- Browse for files and folders in native dialogs, while keeping manual path
  entry available.

- A workbench for Windows Terminal with a black theme, a project explorer,
  a tabbed editor, and a File menu.
- Open folders or individual files from the File menu or command line.
  Edit UTF-8 text and save the active file or all modified files while
  preserving existing line endings.
- Keyboard shortcuts for file commands and navigation, plus mouse support
  for menus, tabs, cursor placement, and scrolling.
- Automatic refresh of the project explorer and active file when they
  change on disk. Flower keeps unsaved edits and blocks conflicting saves.
- A confirmation before quitting with unsaved changes.
- Keyboard text selection in the editor and path dialogs, including Select All
  and selection by character or word. In the editor, `Ctrl+Shift+Up` and
  `Ctrl+Shift+Down` extend the selection one line at a time.
- System clipboard shortcuts to copy, cut, and paste text in the editor and
  path dialogs. Copying in the explorer copies the selected item's path.
- Syntax highlighting for recognized source files, with color for code tokens
  and light-gray comments on the existing black theme.
- A Settings menu with a scrollable keyboard shortcut reference and a General
  section for switching the interface between English and Spanish. The language
  preference is remembered across sessions.
- Reopen the last project with its editor tabs, expanded folders, split views,
  and open panels. While another instance is running, starting Flower without a
  path opens an empty workbench and leaves the remembered session alone.
- Close individual tabs with the mouse or keyboard, or close all tabs in one
  command. Flower asks before discarding unsaved changes.
- Choose and save a border color for the explorer and editor in General
  settings, with nine presets including gray, pink, green, red, blue, and purple.
- A subtle vertical scrollbar shows the current position in long files.
- Split the editor into side-by-side views with independent active files,
  scrolling, and a draggable divider.
- Use the editor toolbar icons to preview Markdown in the active pane or
  beside its source. The read-only preview updates as you edit, including
  unsaved changes.
- Scroll the editor, explorer, and keyboard shortcut list with the mouse wheel
  or by clicking and dragging their scrollbars.
- The status bar shows the active file's detected syntax or, when no file is
  open, the languages inferred from the project root.
- Resize the explorer by dragging its divider, and scroll horizontally when
  file or folder names are too wide.
- Remember the explorer width between sessions.
- Settings → Editing controls visual line wrapping, enabled by default.
  Turning it off makes long lines scroll horizontally without changing the file.
- Select code by dragging the mouse across the editor. The selection stays
  after release, and holding the pointer beyond the text area scrolls it.
- Undo and redo edits per tab with `Ctrl+Z`, `Ctrl+Y`, or `Ctrl+Shift+Z`.
  Delete by word with `Ctrl+Backspace` or `Ctrl+Delete`.
- Run interactive shells inside a resizable terminal panel below the editor.
  Switch sessions from the right-hand list, split a group side by side, or
  close sessions to stop their processes.
- Use the resizable Git panel below the explorer to review changes and diffs,
  stage files, read commit history, commit, manage branches, and publish or
  synchronize with a remote. GitHub CLI integration adds account sign-in and
  browser actions for repositories and pull requests.
- Drag the Git panel's scrollbar or click its track to navigate changes and
  commit history when the list is longer than the panel.
- Drag the scrollbar or click its track to browse each integrated terminal's
  output history, including in split sessions.

### Changed

- Pin the Rust toolchain for consistent builds and check Rust documentation in
  Windows CI.
- Center the README title, summary, and technology badges, and link to
  Spanish, Japanese, Portuguese, French, German, and Chinese translations
  with pipe-separated language links.
- Show Flower running in Windows Terminal below the language links in every README.
- Use a centered, smaller pixel-art Flower logo without a heading divider in
  every README.
- Correct the shortcuts links in every README and explain the Git panel
  controls for unpublished commits.
- Rename the editor and repository to Flower. New installations use the
  `flower` command, and existing profiles and project run files remain usable.
- Use a uniform reversed-row highlight for selected Explorer entries in the
  Terminal theme.
- Color active action buttons with the selected border color in all themes.
- Hide the shortcut editing hint until a key combination is being recorded.
- Use stronger neutral-gray highlights for document matches, text selections,
  and keyboard-focused items.
- Keep editor text visible around the floating document-search popup.
- Move sidebar visibility to General settings. The Explorer and Git / GitHub
  slide out of view together, and project search stays available independently.
- Draw continuous Explorer tree branches with elbows for the last sibling.
  The guides also follow provisional files and folders during creation.
- Synchronize vertical scrolling between Markdown source and its split preview.
- Group the refresh, expand, and close buttons in the Git / GitHub toolbar.
- Expand Rust source and test documentation to explain module responsibilities,
  invariants, and non-obvious behavior for contributors.
- Keep the README focused on Flower's essentials and move detailed user and
  developer guidance into organized documentation under `docs/`.
- License Flower under MIT only and place the license text in the repository
  root for GitHub to detect.
- Document where to find workbench, editor, and Git code, and group input,
  rendering, and session modules by responsibility for contributors.
- Align muted gray indentation guides with the closing braces of nested blocks.
- Clear all editor tabs when switching projects, after confirming if any have
  unsaved changes.
- Frame the top bar around its menu and Flower label at a fixed, compact height.
- Display untracked files as `U` in the Git changes list instead of `??`.
- The top bar shows **Flower** at the right, and the bottom bar shows the path
  of the active file or project folder.
- The tab close button has its own background and highlights on hover.
- General settings uses compact selectors for language, border color, and theme.
- Settings uses roomier layouts and groups keyboard shortcuts by task.
  The selected border color also applies to menus and dialogs.
- Settings keeps descriptions and navigation instructions out of the menus
  and dialogs, with Esc shown on the Cancel and Close buttons.
- The Settings menu uses the same compact row spacing as the File menu.
- Editor and explorer scrollbars hide while navigating with the keyboard
  and reappear when the mouse moves over the pane.
- Horizontal scrollbars use thinner strokes in the editor and explorer.
- Typing updates the display before syntax highlighting, and wrapping
  recalculates only edited lines when the viewport width stays the same.
- Existing syntax colors remain visible while updated highlighting is prepared.
- Source files show their first screen with syntax colors without waiting for
  the whole document to be highlighted. The rest is colored in the background,
  and switching to an unprepared tab prioritizes its colors.
- Split views of the same file keep separate scroll positions and wrap
  layouts, avoiding reflow when scrolling between panes of different widths.
- Long paths in the status bar are shortened so they do not crowd file details.
- Hovering over the explorer divider shows a resize pointer in compatible
  terminals and a double-headed arrow on the divider in Windows Terminal.
- Syntax highlighting recognizes more formats, including TypeScript, TOML,
  and Dockerfiles, and detects scripts from recognized first lines.
- The Git panel separates changes from history, puts its window controls on
  the right, and shows commit titles without hashes or item counts. Long
  titles end in `...` and remain readable in the commit details.
- The Git history shows a compact color-coded branch graph with curved
  connections, a distinct color for each branch path from fork to join, a ring
  for merge commits, and muted author names when space allows. Branch names
  appear in commit details. Bulk staging actions are available from the Git /
  GitHub menu.
- The Git and Terminal resize arrows appear only while hovering over their
  panel dividers.
- The Terminal panel keeps its actions on the right, sizes its separated
  session column to fit compact left-aligned buttons, marks split sessions, and
  lets you drag a full-height divider to resize split shells.

### Fixed

- Use the selected border color for the Git panel's Publish button on branches
  without an upstream.
- Reject extra command-line arguments when requesting help or version output.
- Automatically clear Git and GitHub operation notices after five seconds.
- Keep the Pink border preset visibly pink in the Terminal theme instead of
  relying on the terminal's violet-looking ANSI magenta.
- Remove the underline beneath the text cursor while keeping the native caret.
- Render image previews with native Sixel pixels in Windows Terminal, keeping
  fine details that were lost in character-cell previews.
- Keep the Git commit tooltip next to the mouse pointer and flip it away from
  the terminal edge when needed.
- Wait one second before showing the tooltip for a hovered Git commit.
- Apply saved General and Editing preferences to other open Flower instances
  without reopening their tabs.
- Show the full Git history available locally, including commits reachable
  from remote-tracking branches and tags.
- Enclose every status-bar notice between matching vertical bars.
- Dismiss temporary status-bar messages after five seconds.
- Place filenames directly after their explorer guides and color folder icons
  with the selected workbench border color.
- Keep editor indentation guides at full levels even around aligned comments,
  and use compact explorer guides and folder icons with expansion arrows.
- Show and activate the resize handle on both borders shared by Explorer/Git
  and Editor/Terminal, so either panel can be resized by dragging its divider.
- Explain separately when completion is unavailable for the current language
  and when a Rust file has no Cargo project.

- GitHub actions show a localized setup guide when GitHub CLI is missing, with
  separate copy buttons for installing and signing in and clear steps for
  finishing setup in PowerShell and the browser.
- Wrapped lines keep the original line's indentation for their continuations
  without adding spaces to the document.
- The Git / GitHub panel title appears on its top border, like the Terminal
  panel title.

### Security

- Keep legacy Cargo credential files out of Git in nested projects as well as
  at the repository root.
- Update JSON parsing to fix crashes and validation errors when reading
  malformed input.

[Unreleased]: https://github.com/diegodev-22/flower/compare/v1.4.0...develop
[1.4.0]: https://github.com/diegodev-22/flower/releases/tag/v1.4.0
