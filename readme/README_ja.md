<div align="center">

<p><img src="../docs/assets/flower-wordmark.png" width="420" alt="Flower"></p>

<p>Rust で開発された、Windows と Linux 向けのターミナル IDE です。</p>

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
  <img src="../docs/assets/flower-workbench.png" width="92%" alt="Windows Terminal で動作する Flower。プロジェクトエクスプローラー、Rust エディター、Markdown プレビュー、Git パネル、統合ターミナルで実行中の Claude Code が表示されています">
</p>

</div>

Flower は、プロジェクトエクスプローラー、タブ式エディター、統合ターミナル、
Git によるバージョン管理をひとつにまとめたターミナルベースの開発環境です。

## 手動インストール

**[Linux](../README.md#linux)** · **Windows**

Flower は Windows Terminal 向けです。[リリースページ](https://github.com/diegodev-22/flower/releases)
に公式インストーラーまたは Windows 用バイナリがない場合は、ソースからビルドします。
[Git for Windows](https://git-scm.com/download/win)、
[rustup 経由の Rust](https://rustup.rs/)、および Windows SDK と **C++ によるデスクトップ開発**
ワークロードを含む [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/)
をインストールしてください。その後、PowerShell で実行します。

```powershell
git clone https://github.com/diegodev-22/flower.git
Set-Location flower
git switch develop
rustup toolchain install
cargo install --locked --path . --bin flower
flower --version
```

Cargo は通常 `%USERPROFILE%\.cargo\bin` に `flower.exe` をインストールします。
Windows Terminal で `flower` を実行するか、開くファイルまたはフォルダーを指定します。

```powershell
flower "C:\path\to\project"
```

PowerShell で `flower` が見つからない場合は、Rust の設定後に新しいターミナルを開くか、
`%USERPROFILE%\.cargo\bin\flower.exe` を直接実行してください。
[ワークベンチガイド](../docs/user/workbench.md)も参照してください。

## AI アシスタントによるインストール

Flower をインストールする AI アシスタントは、次の点を守ってください。

- まず[公式リリースページ](https://github.com/diegodev-22/flower/releases)に
  Windows 用インストーラーやバイナリがあるか確認します。ない場合は公式ソースからの
  ビルドが必要であることを説明し、実行してよいか確認します。
- 既存の `flower` を確認してからインストールや置き換えを行います。PowerShell では
  `Get-Command flower -ErrorAction SilentlyContinue` と
  `%USERPROFILE%\.cargo\bin\flower.exe` を確認します。既存の設定やワークスペースデータは
 保持してください。
- Git、Rust、Visual Studio C++ Build Tools、Windows Terminal の有無を確認します。
  不足ソフトウェアのインストールや管理者権限の要求前に確認を取ります。
- ビルド元は `https://github.com/diegodev-22/flower` のみにします。公式リリースがなければ
  最新の開発版として `develop` を使い、**手動インストール**の手順に従います。
- ユーザー単位のインストールを優先します。`PATH` の変更、既存実行ファイルの置換、
  Cargo の `--force`、Windows Terminal の設定変更は事前に許可を得ます。セキュリティ
  保護を無効にしたり、非公式バイナリを使ったりしないでください。
- `Get-Command flower` と `flower --version` で確認し、Windows Terminal から対話型エディターを
  起動します。インストールしたバージョンまたはソースのコミットと、残りの作業を報告します。
  コマンドが見つからない、または起動できない場合は、完了したと報告しないでください。

## 基本操作

| キー | 操作 |
| --- | --- |
| `F10` | メニューを開き、矢印キーと `Enter` で選択します。 |
| `Ctrl+O` / `Ctrl+Shift+O` | ファイル / フォルダーを開きます。 |
| `Ctrl+S` / `Ctrl+Shift+S` | 現在のファイル / 変更したすべてのファイルを保存します。 |
| `F6` | エクスプローラー、エディター、開いているパネル間でフォーカスを移動します。 |
| `F7` / `F8` | 前 / 次のタブに切り替えます。 |
| `F9` / `Shift+F9` | Markdown プレビューを切り替え / ソースの横に表示します。 |
| `Ctrl+Space` / `F4` | コード補完を要求します。 |
| `Ctrl+Q` | Flower を終了します。 |

マウスでファイルを開く、カーソルを置く、テキストを選択する、ペインのサイズを変更する、
スクロールする操作ができます。[エディターガイド](../docs/user/editor.md)と
[キーボードショートカット](../docs/user/workbench.md#default-keyboard-shortcuts)を参照してください。

### Windows Terminal のキー競合

Windows Terminal が `Ctrl+Shift+Up`、`Ctrl+Shift+Down`、または `Ctrl+V` を先に処理する場合が
あります。他の設定を残したまま、`settings.json` の `keybindings` 配列に次を追加します。

```json
{ "keys": "ctrl+shift+up", "id": null },
{ "keys": "ctrl+shift+down", "id": null },
{ "keys": "ctrl+v", "id": null }
```

Microsoft の[キー割り当て解除ガイド](https://learn.microsoft.com/windows/terminal/customize-settings/actions#unbind-keys-disable-keybindings)を参照してください。

## 主な機能

- Rust、JavaScript、TypeScript、Python、C、C++、Java、C# のローカルコード補完。
  [セットアップガイド](../docs/user/code-completion.md)を参照してください。
- 統合ターミナルでソースファイルやプロジェクトのコマンドを実行できます。
  [コードの実行](../docs/user/workbench.md#run-code)を参照してください。
- Git の変更確認、ステージング、履歴、ブランチ管理と、任意の GitHub CLI 連携。
  [Git と GitHub](../docs/user/git-and-github.md)を参照してください。
- **設定**から UI 言語、エディター設定、枠線色、エクスプローラーの位置を選択できます。

## ドキュメントとコントリビューション

- [ドキュメント一覧](../docs/README.md) — ユーザーガイドと開発アーキテクチャ。
- [コントリビューション](../CONTRIBUTING.md) — 開発フロー、規約、ローカルチェック。
- [変更履歴](../CHANGELOG.md) — 主な変更点。

## ライセンス

Flower は [MIT ライセンス](../LICENSE.md)で提供されます。バンドルされた構文定義は
個別のライセンスに従います。[two-face のライセンス情報](https://codeberg.org/CosmicHarper/two-face/src/branch/main/generated/acknowledgements_full.md)を参照してください。
