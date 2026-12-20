<div align="center">

<p><img src="../docs/assets/flower-wordmark.png" width="420" alt="Flower"></p>

<p>Eine mit Rust entwickelte Terminal-IDE für Windows und Linux.</p>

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
  <img src="../docs/assets/flower-workbench.png" width="92%" alt="Flower in Windows Terminal mit Projektexplorer, Rust-Editor, Markdown-Vorschau, Git-Panel und Claude Code im integrierten Terminal">
</p>

</div>

Flower vereint einen Projektexplorer, einen Editor mit Tabs, integrierte Terminals
und Git-Versionsverwaltung in einer terminalbasierten Entwicklungsumgebung.

## Manuelle Installation

**[Linux](../README.md#linux)** · **Windows**

Flower ist für Windows Terminal konzipiert. Falls die [Release-Seite](https://github.com/diegodev-22/flower/releases)
keinen offiziellen Windows-Installer und keine fertige Binärdatei anbietet, muss
Flower aus dem Quellcode erstellt werden. Installiere [Git für Windows](https://git-scm.com/download/win),
[Rust über rustup](https://rustup.rs/) und die [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/)
mit der Workload **Desktopentwicklung mit C++** und dem Windows SDK. Führe danach
in PowerShell Folgendes aus:

```powershell
git clone https://github.com/diegodev-22/flower.git
Set-Location flower
git switch develop
rustup toolchain install
cargo install --locked --path . --bin flower
flower --version
```

Cargo installiert `flower.exe` im `bin`-Ordner, üblicherweise unter
`%USERPROFILE%\.cargo\bin`. Starte `flower` in Windows Terminal oder gib eine
Datei bzw. einen Ordner an:

```powershell
flower "C:\pfad\zum\projekt"
```

Falls PowerShell `flower` nicht findet, öffne nach der Rust-Einrichtung ein
neues Terminal oder starte `%USERPROFILE%\.cargo\bin\flower.exe` direkt.
Weitere Informationen enthält der [Workbench-Leitfaden](../docs/user/workbench.md).

## Installation mit einem KI-Assistenten

Ein KI-Assistent sollte bei der Installation von Flower:

- Zuerst prüfen, ob die [offizielle Release-Seite](https://github.com/diegodev-22/flower/releases)
  einen Windows-Installer oder eine Binärdatei anbietet. Falls nicht, erklären,
  dass der offizielle Quellcode erstellt werden muss, und vorher nachfragen.
- Vor einer Installation oder einem Austausch prüfen, ob `flower` bereits
  installiert ist. In PowerShell `Get-Command flower -ErrorAction SilentlyContinue`
  und `%USERPROFILE%\.cargo\bin\flower.exe` prüfen. Vorhandene Einstellungen und
  Arbeitsbereichsdaten beibehalten.
- Prüfen, ob Git, Rust, Visual Studio C++ Build Tools und Windows Terminal
  verfügbar sind. Vor der Installation fehlender Voraussetzungen oder einer
  Anfrage nach Administratorrechten um Erlaubnis bitten.
- Ausschließlich aus `https://github.com/diegodev-22/flower` erstellen. Solange
  es kein offizielles Release gibt, für den neuesten Entwicklungsstand `develop`
  verwenden und **Manuelle Installation** befolgen.
- Eine Installation für den aktuellen Benutzer bevorzugen. Vor Änderungen an
  `PATH`, dem Ersetzen einer ausführbaren Datei, `--force` oder Änderungen an
  Windows-Terminal-Einstellungen um Erlaubnis bitten. Sicherheitsfunktionen
  nicht deaktivieren und keine Binärdateien aus inoffiziellen Quellen verwenden.
- `Get-Command flower` und `flower --version` ausführen und den interaktiven
  Editor in Windows Terminal starten, nicht im Hintergrund. Version oder
  Quellcode-Commit und noch offene Schritte nennen. Die Installation nicht als
  erfolgreich melden, wenn der Befehl nicht gefunden oder gestartet werden kann.

## Wichtige Tastenkürzel

| Tastenkürzel | Aktion |
| --- | --- |
| `F10` | Menüs öffnen; mit Pfeiltasten und `Enter` einen Befehl auswählen. |
| `Ctrl+O` / `Ctrl+Shift+O` | Datei / Ordner öffnen. |
| `Ctrl+S` / `Ctrl+Shift+S` | Aktuelle Datei / alle geänderten Dateien speichern. |
| `F6` | Fokus zwischen Explorer, Editor und geöffneten Bereichen wechseln. |
| `F7` / `F8` | Zum vorherigen / nächsten Tab wechseln. |
| `F9` / `Shift+F9` | Markdown-Vorschau umschalten / neben dem Quelltext anzeigen. |
| `Ctrl+Space` / `F4` | Codevervollständigungen anfordern. |
| `Ctrl+Q` | Flower beenden. |

Mit der Maus lassen sich Dateien öffnen, Cursor platzieren, Text auswählen,
Bereiche in der Größe ändern und Inhalte scrollen. Siehe den
[Editor-Leitfaden](../docs/user/editor.md) und die
[Tastenkürzel](../docs/user/workbench.md#default-keyboard-shortcuts).

### Tastenkonflikte in Windows Terminal

Windows Terminal fängt möglicherweise `Ctrl+Shift+Up`, `Ctrl+Shift+Down` oder
`Ctrl+V` ab. Füge diese Ausnahmen zum Array `keybindings` in `settings.json`
hinzu und behalte die übrigen Bindungen bei:

```json
{ "keys": "ctrl+shift+up", "id": null },
{ "keys": "ctrl+shift+down", "id": null },
{ "keys": "ctrl+v", "id": null }
```

Siehe Microsofts Anleitung zum [Deaktivieren von Tastenkürzeln](https://learn.microsoft.com/windows/terminal/customize-settings/actions#unbind-keys-disable-keybindings).

## Funktionen

- Lokale Codevervollständigung für Rust, JavaScript, TypeScript, Python, C, C++,
  Java und C#. Siehe den [Einrichtungsleitfaden](../docs/user/code-completion.md).
- Quelldateien und Projektbefehle im integrierten Terminal ausführen. Siehe
  [Code ausführen](../docs/user/workbench.md#run-code).
- Git-Änderungen, Staging, Verlauf, Branches und optionale GitHub-CLI-Integration.
  Siehe [Git und GitHub](../docs/user/git-and-github.md).
- Oberflächensprache, Editoroptionen, Rahmenfarbe und Position des Explorers in
  den **Einstellungen** auswählen.

## Dokumentation und Mitwirken

- [Dokumentationsübersicht](../docs/README.md) — Benutzerhandbücher und Architektur.
- [Mitwirken](../CONTRIBUTING.md) — Workflow, Konventionen und lokale Prüfungen.
- [Änderungsprotokoll](../CHANGELOG.md) — wichtige Änderungen.

## Lizenz

Flower steht unter der [MIT-Lizenz](../LICENSE.md). Mitgelieferte
Syntaxdefinitionen haben eigene Lizenzen; siehe die
[two-face-Danksagungen](https://codeberg.org/CosmicHarper/two-face/src/branch/main/generated/acknowledgements_full.md).
