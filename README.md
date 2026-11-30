# Noria

[![Rust 2024](https://img.shields.io/badge/Rust-2024-9A3412?style=flat-square&logo=rust&logoColor=white)](https://doc.rust-lang.org/edition-guide/rust-2024/index.html)
[![Ratatui](https://img.shields.io/badge/Ratatui-7E22CE?style=flat-square)](https://ratatui.rs/)
[![Crossterm](https://img.shields.io/badge/Crossterm-0F766E?style=flat-square)](https://docs.rs/crossterm/)
[![Windows Terminal](https://img.shields.io/badge/Windows%20Terminal-1D4ED8?style=flat-square)](https://learn.microsoft.com/windows/terminal/)

Noria is an early-stage code editor written in Rust for Windows Terminal.
The workbench has a File menu, a project explorer, and a tabbed editor.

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

## Editor controls

| Shortcut | Action |
| --- | --- |
| `F10` | Open the File menu. Use the arrow keys and `Enter` to choose an action, or `Esc` to close it. |
| `Ctrl+O` / `Ctrl+Shift+O` | Open a file / folder. Enter an absolute path or a path relative to the workspace (or launch directory). |
| `Ctrl+S` / `Ctrl+Shift+S` | Save the active file / all modified files. |
| `F6` | Switch focus between the editor and explorer. |
| `F7` / `F8` | Switch to the previous / next tab. |
| `F5` | Refresh the explorer and the active file. |
| `Ctrl+Q` | Quit; confirm first if there are unsaved changes. |

In the explorer, use `Up` and `Down` to select, `Right` and `Left` to expand or
collapse folders, and `Enter` to open the highlighted item. In the editor, use
the arrow keys, `Home`, `End`, `Page Up`, and `Page Down` to move the cursor.
You can also click menu commands, files, folders, and tabs, click the editor
to position the cursor, and scroll either pane with the mouse wheel.

The editor currently opens UTF-8 text files up to 8 MiB. The explorer and
active file check for external changes while Noria is open. Clean buffers
reload automatically. A tab marked `!` has an external change or an unavailable
file. Noria keeps unsaved edits in memory and refuses to overwrite the changed
file.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for the branching workflow, commit
conventions, and local checks.

## License

Licensed under either the [MIT License](LICENSE-MIT) or the
[Apache License, Version 2.0](LICENSE-APACHE), at your option.
