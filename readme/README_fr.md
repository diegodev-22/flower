<div align="center">

<p><img src="../docs/assets/flower-wordmark.png" width="420" alt="Flower"></p>

<p>Un environnement de développement intégré dans le terminal, développé en Rust pour Windows et Linux.</p>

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
  <img src="../docs/assets/flower-workbench.png" width="92%" alt="Flower dans Windows Terminal avec l’explorateur de projets, l’éditeur Rust, l’aperçu Markdown, le panneau Git et Claude Code en cours d’exécution dans le terminal intégré">
</p>

</div>

Flower réunit un explorateur de projets, un éditeur à onglets, des terminaux
intégrés et le contrôle de version Git dans un environnement de développement
entièrement accessible depuis le terminal.

## Installation manuelle

**[Linux](../README.md#linux)** · **Windows**

Flower est conçu pour Windows Terminal. Si la [page des versions](https://github.com/diegodev-22/flower/releases)
ne propose pas d’installateur officiel ni de binaire Windows, compilez le code source.
Installez [Git pour Windows](https://git-scm.com/download/win),
[Rust avec rustup](https://rustup.rs/) et [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/)
avec la charge de travail **Développement Desktop en C++** et le Windows SDK.
Puis exécutez dans PowerShell :

```powershell
git clone https://github.com/diegodev-22/flower.git
Set-Location flower
git switch develop
rustup toolchain install
cargo install --locked --path . --bin flower
flower --version
```

Cargo installe `flower.exe` dans son dossier `bin`, généralement
`%USERPROFILE%\.cargo\bin`. Lancez `flower` depuis Windows Terminal ou indiquez
un fichier ou un dossier à ouvrir :

```powershell
flower "C:\chemin\vers\projet"
```

Si PowerShell ne trouve pas `flower`, ouvrez un nouveau terminal après la
configuration de Rust ou lancez `%USERPROFILE%\.cargo\bin\flower.exe`.
Consultez le [guide de l’espace de travail](../docs/user/workbench.md).

## Installation avec un assistant IA

Lors de l’installation de Flower, un assistant IA doit :

- Vérifier d’abord si la [page officielle des versions](https://github.com/diegodev-22/flower/releases)
  propose un installateur ou un binaire Windows. Sinon, expliquer qu’il faut
  compiler le dépôt officiel et demander confirmation.
- Vérifier si `flower` est déjà installé avant toute installation ou substitution.
  Dans PowerShell, vérifier `Get-Command flower -ErrorAction SilentlyContinue` et
  `%USERPROFILE%\.cargo\bin\flower.exe`. Préserver les préférences et données des
  espaces de travail existants.
- Vérifier la présence de Git, Rust, Visual Studio C++ Build Tools et Windows
  Terminal. Demander l’autorisation avant d’installer des prérequis ou de
  solliciter les droits administrateur.
- Compiler uniquement depuis `https://github.com/diegodev-22/flower`. En
  l’absence de version officielle, utiliser `develop` pour la dernière version
  de développement et suivre **Installation manuelle**.
- Privilégier une installation pour l’utilisateur courant. Demander avant de
  modifier `PATH`, remplacer un exécutable, utiliser `--force` ou modifier les
  paramètres de Windows Terminal. Ne pas désactiver les protections de sécurité
  et ne pas utiliser de binaires provenant de sources non officielles.
- Vérifier `Get-Command flower` et `flower --version`, puis lancer l’éditeur
  interactif depuis Windows Terminal, et non en arrière-plan. Indiquer la version
  ou le commit installé et les étapes restantes. Ne pas déclarer l’installation
  terminée si la commande est introuvable ou ne démarre pas.

## Raccourcis essentiels

| Raccourci | Action |
| --- | --- |
| `F10` | Ouvrir les menus ; choisir avec les flèches et `Entrée`. |
| `Ctrl+O` / `Ctrl+Shift+O` | Ouvrir un fichier / un dossier. |
| `Ctrl+S` / `Ctrl+Shift+S` | Enregistrer le fichier actuel / tous les fichiers modifiés. |
| `F6` | Passer du focus entre l’explorateur, l’éditeur et les panneaux ouverts. |
| `F7` / `F8` | Passer à l’onglet précédent / suivant. |
| `F9` / `Shift+F9` | Basculer l’aperçu Markdown / l’afficher à côté du code source. |
| `Ctrl+Space` / `F4` | Demander des suggestions de code. |
| `Ctrl+Q` | Quitter Flower. |

La souris permet d’ouvrir des fichiers, placer le curseur, sélectionner du texte,
redimensionner les panneaux et faire défiler. Consultez le
[guide de l’éditeur](../docs/user/editor.md) et les
[raccourcis clavier](../docs/user/workbench.md#default-keyboard-shortcuts).

### Conflits de touches dans Windows Terminal

Windows Terminal peut intercepter `Ctrl+Shift+Up`, `Ctrl+Shift+Down` ou `Ctrl+V`.
Ajoutez ces exceptions au tableau `keybindings` de `settings.json` sans supprimer
les autres raccourcis :

```json
{ "keys": "ctrl+shift+up", "id": null },
{ "keys": "ctrl+shift+down", "id": null },
{ "keys": "ctrl+v", "id": null }
```

Consultez le guide Microsoft pour [désactiver des raccourcis](https://learn.microsoft.com/windows/terminal/customize-settings/actions#unbind-keys-disable-keybindings).

## Fonctionnalités

- Complétion locale pour Rust, JavaScript, TypeScript, Python, C, C++, Java et C#.
  Consultez le [guide de configuration](../docs/user/code-completion.md).
- Exécution de fichiers source et de commandes de projet dans le terminal intégré.
  Consultez [Exécuter du code](../docs/user/workbench.md#run-code).
- Modifications Git, indexation, historique, branches et intégration facultative
  avec GitHub CLI. Consultez [Git et GitHub](../docs/user/git-and-github.md).
- Choix de la langue, des options de l’éditeur, de la couleur de bordure et de la
  position de l’explorateur dans **Paramètres**.

## Documentation et contribution

- [Index de la documentation](../docs/README.md) — guides utilisateur et architecture.
- [Contribution](../CONTRIBUTING.md) — workflow, conventions et vérifications locales.
- [Journal des modifications](../CHANGELOG.md) — changements notables.

## Licence

Flower est distribué sous la [licence MIT](../LICENSE.md). Les définitions de
syntaxe incluses disposent de leurs propres licences ; consultez les
[remerciements de two-face](https://codeberg.org/CosmicHarper/two-face/src/branch/main/generated/acknowledgements_full.md).
