<div align="center">

<p><img src="../docs/assets/flower-wordmark.png" width="420" alt="Flower"></p>

<p>Uma IDE de terminal desenvolvida em Rust para Windows e Linux.</p>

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
  <img src="../docs/assets/flower-workbench.png" width="92%" alt="Flower no Windows Terminal com o explorador de projetos, o editor Rust, a prévia de Markdown, o painel do Git e o Claude Code em execução no terminal integrado">
</p>

</div>

O Flower reúne um explorador de projetos, editor com abas, terminais integrados
e controle de versão com Git em um único ambiente de desenvolvimento no terminal.

## Instalação manual

**[Linux](../README.md#linux)** · **Windows**

O Flower foi desenvolvido para o Windows Terminal. Se a [página de versões](https://github.com/diegodev-22/flower/releases)
não oferecer um instalador oficial ou binário para Windows, compile o código-fonte.
Instale o [Git para Windows](https://git-scm.com/download/win),
[Rust pelo rustup](https://rustup.rs/) e o [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/)
com a carga de trabalho **Desenvolvimento para desktop com C++** e o Windows SDK.
Depois, execute no PowerShell:

```powershell
git clone https://github.com/diegodev-22/flower.git
Set-Location flower
git switch develop
rustup toolchain install
cargo install --locked --path . --bin flower
flower --version
```

O Cargo instala `flower.exe` na pasta `bin`, geralmente em `%USERPROFILE%\.cargo\bin`.
Inicie `flower` no Windows Terminal ou informe um arquivo ou pasta:

```powershell
flower "C:\caminho\para\projeto"
```

Se o PowerShell não encontrar `flower`, abra um novo terminal após configurar o Rust
ou execute `%USERPROFILE%\.cargo\bin\flower.exe`. Consulte o
[guia do ambiente de trabalho](../docs/user/workbench.md).

## Instalação com um assistente de IA

Ao instalar o Flower, um assistente de IA deve:

- Verificar primeiro se a [página oficial de versões](https://github.com/diegodev-22/flower/releases)
  oferece um instalador ou binário para Windows. Caso contrário, explicar que é
  necessário compilar o repositório oficial e pedir confirmação.
- Verificar se `flower` já está instalado antes de instalar ou substituir algo.
  No PowerShell, consultar `Get-Command flower -ErrorAction SilentlyContinue` e
  `%USERPROFILE%\.cargo\bin\flower.exe`. Preservar as configurações e os dados
  dos espaços de trabalho existentes.
- Verificar se Git, Rust, Visual Studio C++ Build Tools e Windows Terminal estão
  disponíveis. Pedir autorização antes de instalar requisitos ou solicitar
  acesso de administrador.
- Compilar somente a partir de `https://github.com/diegodev-22/flower`. Sem uma
  versão oficial disponível, usar `develop` para obter a versão de desenvolvimento
  mais recente e seguir **Instalação manual**.
- Preferir uma instalação por usuário. Pedir autorização antes de alterar `PATH`,
  substituir um executável, usar `--force` ou modificar as configurações do
  Windows Terminal. Não desativar proteções de segurança nem usar binários de
  fontes não oficiais.
- Verificar `Get-Command flower` e `flower --version` e iniciar o editor interativo
  no Windows Terminal, não em segundo plano. Informar a versão ou o commit instalado
  e as etapas restantes. Não afirmar que a instalação foi concluída se o comando
  não puder ser encontrado ou iniciado.

## Atalhos essenciais

| Atalho | Ação |
| --- | --- |
| `F10` | Abrir os menus; use as setas e `Enter` para escolher. |
| `Ctrl+O` / `Ctrl+Shift+O` | Abrir um arquivo / uma pasta. |
| `Ctrl+S` / `Ctrl+Shift+S` | Salvar o arquivo atual / todos os arquivos modificados. |
| `F6` | Alternar o foco entre o explorador, o editor e os painéis abertos. |
| `F7` / `F8` | Alternar para a aba anterior / seguinte. |
| `F9` / `Shift+F9` | Alternar a pré-visualização Markdown / exibi-la ao lado do código-fonte. |
| `Ctrl+Space` / `F4` | Solicitar sugestões de código. |
| `Ctrl+Q` | Sair do Flower. |

Use o mouse para abrir arquivos, posicionar o cursor, selecionar texto, redimensionar
painéis e rolar. Consulte o [guia do editor](../docs/user/editor.md) e os
[atalhos de teclado](../docs/user/workbench.md#default-keyboard-shortcuts).

### Conflitos de teclas no Windows Terminal

O Windows Terminal pode capturar `Ctrl+Shift+Up`, `Ctrl+Shift+Down` ou `Ctrl+V`.
Adicione estas exceções ao array `keybindings` de `settings.json`, mantendo os
demais atalhos:

```json
{ "keys": "ctrl+shift+up", "id": null },
{ "keys": "ctrl+shift+down", "id": null },
{ "keys": "ctrl+v", "id": null }
```

Consulte o guia da Microsoft para [desvincular teclas](https://learn.microsoft.com/windows/terminal/customize-settings/actions#unbind-keys-disable-keybindings).

## Recursos

- Autocompletar local para Rust, JavaScript, TypeScript, Python, C, C++, Java e C#.
  Consulte o [guia de configuração](../docs/user/code-completion.md).
- Execute arquivos e comandos de projeto no terminal integrado. Consulte
  [Executar código](../docs/user/workbench.md#run-code).
- Alterações do Git, preparação, histórico, branches e integração opcional com GitHub CLI.
  Consulte [Git e GitHub](../docs/user/git-and-github.md).
- Escolha o idioma da interface, as opções do editor, a cor da borda e a posição
  do explorador em **Configurações**.

## Documentação e contribuição

- [Índice da documentação](../docs/README.md) — guias do usuário e arquitetura.
- [Como contribuir](../CONTRIBUTING.md) — fluxo de trabalho, convenções e verificações locais.
- [Registro de alterações](../CHANGELOG.md) — mudanças importantes.

## Licença

Flower é distribuído sob a [licença MIT](../LICENSE.md). As definições de sintaxe
incluídas têm licenças próprias; consulte os
[créditos do two-face](https://codeberg.org/CosmicHarper/two-face/src/branch/main/generated/acknowledgements_full.md).
