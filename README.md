<div align="center">

<p><img src="docs/assets/flower-wordmark.png" width="420" alt="Flower"></p>

<p>A terminal IDE built with Rust for Windows Terminal.</p>

<p>
  <a href="https://doc.rust-lang.org/edition-guide/rust-2024/index.html"><img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-9A3412?style=flat-square&logo=rust&logoColor=white"></a>
  <a href="https://ratatui.rs/"><img alt="Ratatui" src="https://img.shields.io/badge/Ratatui-7E22CE?style=flat-square"></a>
  <a href="https://docs.rs/crossterm/"><img alt="Crossterm" src="https://img.shields.io/badge/Crossterm-0F766E?style=flat-square"></a>
  <a href="https://learn.microsoft.com/windows/terminal/"><img alt="Windows Terminal" src="https://img.shields.io/badge/Windows%20Terminal-1D4ED8?style=flat-square"></a>
</p>

<p>
  <a href="README.md">English</a> |
  <a href="readme/README_es.md">Español</a> |
  <a href="readme/README_ja.md">日本語</a> |
  <a href="readme/README_pt.md">Português</a> |
  <a href="readme/README_fr.md">Français</a> |
  <a href="readme/README_de.md">Deutsch</a> |
  <a href="readme/README_zh.md">简体中文</a>
</p>

<p>
  <img src="docs/assets/flower-workbench.png" width="92%" alt="Flower in Windows Terminal with the project explorer, Rust editor, Markdown preview, Git panel, and Claude Code running in the integrated terminal">
</p>

</div>

Flower brings a project explorer, tabbed editor, integrated terminals, and Git
source control together in one terminal-based development environment.

## Manual installation

Flower is designed for Windows Terminal. If the
[releases page](https://github.com/diegodev-22/flower/releases) does not provide
an official Windows installer or prebuilt binary, install it from source.
Install [Git for Windows](https://git-scm.com/download/win),
[Rust via rustup](https://rustup.rs/), and the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/)
with the **Desktop development with C++** workload and Windows SDK. Then run in
PowerShell:

```powershell
git clone https://github.com/diegodev-22/flower.git
Set-Location flower
git switch develop
rustup toolchain install
cargo install --locked --path . --bin flower
flower --version
```

Cargo installs `flower.exe` in its `bin` directory, usually
`%USERPROFILE%\.cargo\bin`. Start Flower from Windows Terminal with `flower`, or
pass a file or folder to open it directly:

```powershell
flower "C:\path\to\project"
```

If PowerShell cannot find `flower`, open a new terminal after Rust setup or run
`%USERPROFILE%\.cargo\bin\flower.exe` directly. See the
[workbench guide](docs/user/workbench.md) for startup and session details.

## Installation with an AI assistant

When asked to install Flower, an AI assistant should:

- Check the official [releases page](https://github.com/diegodev-22/flower/releases)
  for a Windows installer or binary first. If none is available, explain that
  installation requires building from the official source repository and
  confirm that this is acceptable.
- Check whether `flower` is already installed before replacing or installing
  anything. In PowerShell, check `Get-Command flower -ErrorAction SilentlyContinue`
  and `%USERPROFILE%\.cargo\bin\flower.exe`. Preserve existing Flower settings
  and workspace data.
- Verify that Git, Rust, Visual Studio C++ Build Tools, and Windows Terminal
  are available. Ask before installing missing prerequisites or requesting
  administrator access.
- Build only from `https://github.com/diegodev-22/flower`. Use an official
  release when one exists; otherwise use `develop` for the latest development
  build. Follow the prerequisites and commands in **Manual installation**.
- Prefer a per-user install. Ask before changing `PATH`, replacing an existing
  executable, using Cargo's `--force` option, or modifying Windows Terminal
  settings. Do not disable security protections or use binaries from unofficial
  sources.
- Verify the installed command with `Get-Command flower` and `flower --version`.
  Launch the interactive editor from Windows Terminal, not a background or
  non-interactive shell. Report the release version or source commit and any
  remaining setup steps; do not claim installation succeeded if the command
  cannot be found or launched.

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
| `Ctrl+Q` | Quit Flower. |

Use the mouse to open files, place the cursor, select text, resize panes, and
scroll. See the [editor guide](docs/user/editor.md) for editing details and
[Keyboard Shortcuts](docs/user/workbench.md#default-keyboard-shortcuts) for more keys.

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
- Run active source files and project commands in the integrated terminal.
  See [Run code](docs/user/workbench.md#run-code) for supported tools.
- Git changes, staging, history, branches, and optional GitHub CLI integration.
  See [Git and GitHub](docs/user/git-and-github.md).
- Choose the interface language, editor options, border color, and Explorer
  side in **Settings**.

## Documentation and contributing

- [Documentation index](docs/README.md) — user guides and developer architecture.
- [Contributing](CONTRIBUTING.md) — workflow, code conventions, and local checks.
- [Changelog](CHANGELOG.md) — notable changes.

## License

Flower is licensed under the [MIT License](LICENSE.md). Bundled syntax
definitions have their own licenses; see the
[two-face acknowledgements](https://codeberg.org/CosmicHarper/two-face/src/branch/main/generated/acknowledgements_full.md).
