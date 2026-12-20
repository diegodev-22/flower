<div align="center">

<p><img src="../docs/assets/flower-wordmark.png" width="420" alt="Flower"></p>

<p>使用 Rust 构建、面向 Windows 和 Linux 的终端 IDE。</p>

<p>
  <a href="https://doc.rust-lang.org/edition-guide/rust-2024/index.html"><img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-9A3412?style=flat-square&logo=rust&logoColor=white"></a>
  <a href="https://ratatui.rs/"><img alt="Ratatui" src="https://img.shields.io/badge/Ratatui-7E22CE?style=flat-square"></a>
  <a href="https://docs.rs/crossterm/"><img alt="Crossterm" src="https://img.shields.io/badge/Crossterm-0F766E?style=flat-square"></a>
  <a href="https://learn.microsoft.com/windows/terminal/"><img alt="Windows Terminal" src="https://img.shields.io/badge/Windows%20Terminal-1D4ED8?style=flat-square"></a>
</p>

<p>
  <a href="../README.md">English</a> |
  <a href="README_es.md">Español</a> |
  <a href="README_ja.md">日本語</a> |
  <a href="README_pt.md">Português</a> |
  <a href="README_fr.md">Français</a> |
  <a href="README_de.md">Deutsch</a> |
  <a href="README_zh.md">简体中文</a>
</p>

<p>
  <img src="../docs/assets/flower-workbench.png" width="92%" alt="Windows Terminal 中的 Flower，展示项目资源管理器、Rust 编辑器、Markdown 预览、Git 面板，以及在集成终端中运行的 Claude Code">
</p>

</div>

Flower 将项目资源管理器、标签式编辑器、集成终端和 Git 版本控制整合到一个
基于终端的开发环境中。

## 手动安装

**[Linux](../README.md#linux)** · **Windows**

Flower 专为 Windows Terminal 设计。如果[发布页面](https://github.com/diegodev-22/flower/releases)
没有提供官方 Windows 安装程序或预编译二进制文件，请从源代码构建。请安装
[Git for Windows](https://git-scm.com/download/win)、
[通过 rustup 安装的 Rust](https://rustup.rs/)，以及包含 **使用 C++ 的桌面开发**
工作负载和 Windows SDK 的 [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/)。
然后在 PowerShell 中运行：

```powershell
git clone https://github.com/diegodev-22/flower.git
Set-Location flower
git switch develop
rustup toolchain install
cargo install --locked --path . --bin flower
flower --version
```

Cargo 会将 `flower.exe` 安装到 `bin` 目录，通常是 `%USERPROFILE%\.cargo\bin`。
在 Windows Terminal 中运行 `flower`，也可以传入要打开的文件或文件夹：

```powershell
flower "C:\path\to\project"
```

如果 PowerShell 找不到 `flower`，请在配置 Rust 后打开新的终端，或直接运行
`%USERPROFILE%\.cargo\bin\flower.exe`。请参阅[工作台指南](../docs/user/workbench.md)。

## 使用 AI 助手安装

AI 助手安装 Flower 时应当：

- 首先检查[官方发布页面](https://github.com/diegodev-22/flower/releases)是否提供
  Windows 安装程序或二进制文件。如果没有，应说明需要从官方源代码构建并征求同意。
- 在安装或替换之前检查是否已经安装 `flower`。在 PowerShell 中检查
  `Get-Command flower -ErrorAction SilentlyContinue` 和
  `%USERPROFILE%\.cargo\bin\flower.exe`。保留现有 Flower 设置和工作区数据。
- 确认 Git、Rust、Visual Studio C++ Build Tools 和 Windows Terminal 均可用。
  安装缺少的依赖或请求管理员权限前，先征求同意。
- 仅从 `https://github.com/diegodev-22/flower` 构建。尚无官方版本时，使用
  `develop` 获取最新开发版本，并遵循**手动安装**步骤。
- 优先为当前用户安装。修改 `PATH`、替换现有可执行文件、使用 Cargo 的
  `--force` 或修改 Windows Terminal 设置前，先征求同意。不要关闭安全保护，
  也不要使用非官方来源的二进制文件。
- 使用 `Get-Command flower` 和 `flower --version` 验证，并从 Windows Terminal
  启动交互式编辑器，而不是在后台或非交互式 shell 中运行。报告安装版本或源代码
  commit 及剩余步骤；如果命令无法找到或启动，不要声称安装成功。

## 常用快捷键

| 快捷键 | 操作 |
| --- | --- |
| `F10` | 打开菜单；使用方向键和 `Enter` 选择命令。 |
| `Ctrl+O` / `Ctrl+Shift+O` | 打开文件 / 文件夹。 |
| `Ctrl+S` / `Ctrl+Shift+S` | 保存当前文件 / 所有已修改文件。 |
| `F6` | 在资源管理器、编辑器和已打开面板之间切换焦点。 |
| `F7` / `F8` | 切换到上一个 / 下一个标签页。 |
| `F9` / `Shift+F9` | 切换 Markdown 预览 / 在源文件旁显示预览。 |
| `Ctrl+Space` / `F4` | 请求代码补全。 |
| `Ctrl+Q` | 退出 Flower。 |

可以使用鼠标打开文件、放置光标、选择文本、调整面板大小和滚动。请参阅
[编辑器指南](../docs/user/editor.md)和[键盘快捷键](../docs/user/workbench.md#default-keyboard-shortcuts)。

### Windows Terminal 快捷键冲突

Windows Terminal 可能会拦截 `Ctrl+Shift+Up`、`Ctrl+Shift+Down` 或 `Ctrl+V`。
请将以下解绑项添加到 `settings.json` 的 `keybindings` 数组中，并保留其他绑定：

```json
{ "keys": "ctrl+shift+up", "id": null },
{ "keys": "ctrl+shift+down", "id": null },
{ "keys": "ctrl+v", "id": null }
```

请参阅 Microsoft 的[取消快捷键绑定指南](https://learn.microsoft.com/windows/terminal/customize-settings/actions#unbind-keys-disable-keybindings)。

## 功能

- 为 Rust、JavaScript、TypeScript、Python、C、C++、Java 和 C# 提供本地代码补全。
  请参阅[配置指南](../docs/user/code-completion.md)。
- 在集成终端中运行源文件和项目命令。请参阅[运行代码](../docs/user/workbench.md#run-code)。
- 查看 Git 更改、暂存文件、浏览历史、管理分支，并可选集成 GitHub CLI。
  请参阅[Git 与 GitHub](../docs/user/git-and-github.md)。
- 在**设置**中选择界面语言、编辑器选项、边框颜色和资源管理器位置。

## 文档与贡献

- [文档索引](../docs/README.md) — 用户指南和开发架构。
- [参与贡献](../CONTRIBUTING.md) — 工作流、代码规范和本地检查。
- [更新日志](../CHANGELOG.md) — 重要变更。

## 许可证

Flower 使用 [MIT 许可证](../LICENSE.md)。捆绑的语法定义遵循各自的许可证，
详见[two-face 致谢](https://codeberg.org/CosmicHarper/two-face/src/branch/main/generated/acknowledgements_full.md)。
