# Noria

[![Rust 2024](https://img.shields.io/badge/Rust-2024-9A3412?style=flat-square&logo=rust&logoColor=white)](https://doc.rust-lang.org/edition-guide/rust-2024/index.html)
[![Ratatui](https://img.shields.io/badge/Ratatui-7E22CE?style=flat-square)](https://ratatui.rs/)
[![Crossterm](https://img.shields.io/badge/Crossterm-0F766E?style=flat-square)](https://docs.rs/crossterm/)
[![Windows Terminal](https://img.shields.io/badge/Windows%20Terminal-1D4ED8?style=flat-square)](https://learn.microsoft.com/windows/terminal/)

Noria is an early-stage code editor for Windows Terminal, built with Rust. It
combines a project explorer, a tabbed editor, integrated terminals, and Git
source control.

## Getting started

Install [Rust via rustup](https://rustup.rs/) and the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/)
with the **Desktop development with C++** workload and Windows SDK. Then run:

```powershell
git clone https://github.com/diegodev-22/noria.git
Set-Location noria
git switch develop
rustup toolchain install
cargo run --locked -- .
```

Pass a file or folder instead of `.` to open another path. See the
[workbench guide](docs/user/workbench.md) for startup and session details.

## Essential controls

| Shortcut | Action |
| --- | --- |
| `F10` | Open menus; use arrow keys and `Enter` to choose a command. |
| `Ctrl+O` / `Ctrl+Shift+O` | Open a file / folder. |
| `Ctrl+S` / `Ctrl+Shift+S` | Save the current file / all modified files. |
| `F6` | Move focus between the explorer, editor, and open panels. |
| `F7` / `F8` | Switch to the previous / next tab. |
| `F9` / `Shift+F9` | Toggle Markdown preview / show it beside the source. |
| `Ctrl+Space` / `F4` | Request code completions. |
| `Ctrl+Q` | Quit Noria. |

Use the mouse to open files, place the cursor, select text, resize panes, and
scroll. See the [editor guide](docs/user/editor.md) for editing details and
[Keyboard Shortcuts](docs/user/workbench.md#keyboard-shortcuts) for more keys.

### Windows Terminal key conflicts

Windows Terminal may capture `Ctrl+Shift+Up`, `Ctrl+Shift+Down`, or `Ctrl+V`.
Add these unbindings to the `keybindings` array in `settings.json` (keep your
other bindings):

```json
{ "keys": "ctrl+shift+up", "id": null },
{ "keys": "ctrl+shift+down", "id": null },
{ "keys": "ctrl+v", "id": null }
```

See Microsoft's guide to [unbinding keys](https://learn.microsoft.com/windows/terminal/customize-settings/actions#unbind-keys-disable-keybindings).

## Features

- Local code completion for Rust, JavaScript, TypeScript, Python, C, C++, Java,
  and C#. See the [setup guide](docs/user/code-completion.md).
- Git changes, staging, history, branches, and optional GitHub CLI integration.
  See [Git and GitHub](docs/user/git-and-github.md).
- Choose the interface language, editor options, border color, and Explorer
  side in **Settings**.

## Documentation and contributing

- [Documentation index](docs/README.md) — user guides and developer architecture.
- [Contributing](CONTRIBUTING.md) — workflow, code conventions, and local checks.
- [Changelog](CHANGELOG.md) — notable changes.

## License

Noria is available under either the [MIT License](license/LICENSE-MIT) or the
[Apache License 2.0](license/LICENSE-APACHE), at your option. Bundled syntax
definitions have their own licenses; see the
[two-face acknowledgements](https://codeberg.org/CosmicHarper/two-face/src/branch/main/generated/acknowledgements_full.md).
