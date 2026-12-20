<div align="center">

<p><img src="../docs/assets/flower-wordmark.png" width="420" alt="Flower"></p>

<p>Un IDE de terminal creado con Rust para Windows y Linux.</p>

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
  <img src="../docs/assets/flower-workbench.png" width="92%" alt="Flower en Windows Terminal con el explorador de proyectos, el editor de Rust, la vista previa de Markdown, el panel de Git y Claude Code en la terminal integrada">
</p>

</div>

Flower reúne un explorador de proyectos, un editor con pestañas, terminales
integradas y control de versiones con Git en un solo entorno de desarrollo
basado en terminal.

## Instalación manual

**[Linux](../README.md#linux)** · **Windows**

Flower está diseñado para Windows Terminal. Si la [página de versiones](https://github.com/diegodev-22/flower/releases)
no ofrece un instalador oficial o un binario de Windows, puedes compilarlo desde
el código fuente. Instala [Git para Windows](https://git-scm.com/download/win),
[Rust mediante rustup](https://rustup.rs/) y [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/)
con la carga **Desarrollo para el escritorio con C++** y el Windows SDK. Después,
ejecuta en PowerShell:

```powershell
git clone https://github.com/diegodev-22/flower.git
Set-Location flower
git switch develop
rustup toolchain install
cargo install --locked --path . --bin flower
flower --version
```

Cargo instala `flower.exe` en su carpeta `bin`, normalmente
`%USERPROFILE%\.cargo\bin`. Ejecuta `flower` desde Windows Terminal o indica un
archivo o carpeta:

```powershell
flower "C:\ruta\al\proyecto"
```

Si PowerShell no encuentra `flower`, abre una terminal nueva después de
configurar Rust o ejecuta `%USERPROFILE%\.cargo\bin\flower.exe`. Consulta la
[guía del entorno de trabajo](../docs/user/workbench.md).

## Instalación con un asistente de IA

Al instalar Flower, un asistente de IA debe:

- Comprobar primero si hay un instalador o binario oficial en la
  [página de versiones](https://github.com/diegodev-22/flower/releases). Si no
  existe, explicar que es necesario compilar el repositorio oficial y pedir
  confirmación.
- Verificar si `flower` ya está instalado antes de reemplazarlo o instalarlo.
  En PowerShell, comprobar `Get-Command flower -ErrorAction SilentlyContinue` y
  `%USERPROFILE%\.cargo\bin\flower.exe`. Conservar la configuración y los datos
  de los espacios de trabajo existentes.
- Verificar que Git, Rust, Visual Studio C++ Build Tools y Windows Terminal estén
  disponibles. Preguntar antes de instalar requisitos o solicitar permisos de
  administrador.
- Compilar únicamente desde `https://github.com/diegodev-22/flower`. Si aún no
  hay una versión oficial, usar `develop` para obtener la compilación de
  desarrollo más reciente y seguir los pasos de **Instalación manual**.
- Preferir una instalación para el usuario actual. Pedir permiso antes de
  modificar `PATH`, reemplazar un ejecutable, usar `--force` o cambiar la
  configuración de Windows Terminal. No desactivar protecciones de seguridad ni
  usar binarios de fuentes no oficiales.
- Verificar `Get-Command flower` y `flower --version`. Abrir el editor
  interactivo en Windows Terminal, no en una consola en segundo plano. Informar
  la versión o el commit instalado y los pasos pendientes; no afirmar que la
  instalación terminó si no se puede encontrar o iniciar el comando.

## Atajos esenciales

| Atajo | Acción |
| --- | --- |
| `F10` | Abrir los menús; usar las flechas y `Enter` para elegir. |
| `Ctrl+O` / `Ctrl+Shift+O` | Abrir un archivo / una carpeta. |
| `Ctrl+S` / `Ctrl+Shift+S` | Guardar el archivo actual / todos los archivos modificados. |
| `F6` | Cambiar el foco entre el explorador, el editor y los paneles abiertos. |
| `F7` / `F8` | Cambiar a la pestaña anterior / siguiente. |
| `F9` / `Shift+F9` | Alternar la vista previa de Markdown / mostrarla junto al código. |
| `Ctrl+Space` / `F4` | Solicitar sugerencias de código. |
| `Ctrl+Q` | Salir de Flower. |

Usa el ratón para abrir archivos, colocar el cursor, seleccionar texto, cambiar
el tamaño de los paneles y desplazarte. Consulta la [guía del editor](../docs/user/editor.md)
y los [atajos de teclado](../docs/user/workbench.md#default-keyboard-shortcuts).

### Conflictos de teclas en Windows Terminal

Windows Terminal puede interceptar `Ctrl+Shift+Up`, `Ctrl+Shift+Down` o `Ctrl+V`.
Añade estas excepciones al arreglo `keybindings` de `settings.json` sin quitar
los demás atajos:

```json
{ "keys": "ctrl+shift+up", "id": null },
{ "keys": "ctrl+shift+down", "id": null },
{ "keys": "ctrl+v", "id": null }
```

Consulta la guía de Microsoft para [desactivar atajos](https://learn.microsoft.com/windows/terminal/customize-settings/actions#unbind-keys-disable-keybindings).

## Funciones

- Autocompletado local para Rust, JavaScript, TypeScript, Python, C, C++, Java y C#.
  Consulta la [guía de configuración](../docs/user/code-completion.md).
- Ejecuta archivos y comandos de proyecto en la terminal integrada. Consulta
  [Ejecutar código](../docs/user/workbench.md#run-code).
- Cambios de Git, preparación, historial, ramas e integración opcional con GitHub CLI.
  Consulta [Git y GitHub](../docs/user/git-and-github.md).
- Elige el idioma, las opciones del editor, el color del borde y la posición del
  explorador en **Configuración**.

## Documentación y contribuciones

- [Índice de documentación](../docs/README.md) — guías de usuario y arquitectura.
- [Contribuir](../CONTRIBUTING.md) — flujo de trabajo, convenciones y comprobaciones.
- [Registro de cambios](../CHANGELOG.md) — cambios importantes.

## Licencia

Flower se distribuye bajo la [licencia MIT](../LICENSE.md). Las definiciones de
sintaxis incluidas tienen sus propias licencias; consulta los
[reconocimientos de two-face](https://codeberg.org/CosmicHarper/two-face/src/branch/main/generated/acknowledgements_full.md).
