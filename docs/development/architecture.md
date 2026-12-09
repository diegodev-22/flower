# Architecture

Flower is a single Rust 2024 application crate. The terminal UI uses Ratatui
with Crossterm; application behavior is kept separate from terminal rendering
so most editing and workbench behavior can be tested without opening a real
terminal.

## Application flow

`src/main.rs` loads settings, parses the optional startup path, and starts the
application. `src/terminal/` owns terminal setup, event polling, drawing, and
restoration. `src/app/` owns workbench state, commands, and keyboard and mouse
input. Commands share the same behavior regardless of whether they are
triggered from a menu, a shortcut, or a mouse target.

`src/ui/` lays out the workbench, renders panes and dialogs, and records the
screen regions used for mouse hit testing. `src/editor/` owns document text,
cursor movement, undo, wrapping, and syntax highlighting. Keep terminal APIs
out of editor-core behavior where possible.

## Module map

| Area | Responsibility |
| --- | --- |
| `src/app/input/` | Keyboard and mouse event routing. |
| `src/app/editor_tabs.rs` | Tabs, split views, and Markdown preview state. |
| `src/app/workspace/` | Opening projects and restoring workspace sessions. |
| `src/app/source_control/` | Git and GitHub commands and repository state. |
| `src/app/line_markers.rs`, `src/ui/editor/line_markers.rs` | Schedule and render Git change markers. |
| `src/app/completion.rs`, `src/lsp/` | Completion orchestration and language-server adapters. |
| `src/editor/` | Text buffers, editing operations, and syntax highlighting. |
| `src/settings/` | User preferences and persistence. |
| `src/terminal/` | Terminal lifecycle, input loop, and integrated shells. |
| `src/ui/` | Layout, rendering, and mouse targets. |
| `src/i18n/`, `locales/` | Fluent message loading and English/Spanish catalogs. |
| `tests/` | Integration and unit tests. |

## Tests

Unit test bodies live under `tests/unit/` and are linked from their owning
modules with `#[path]` when private behavior needs coverage. Workbench tests use
Ratatui's in-memory `TestBackend` and normal application commands and input
events. Integration tests under `tests/` exercise behavior through regular
entry points.

Run the checks listed in [Contributing](../../CONTRIBUTING.md#local-checks)
before submitting Rust changes. New Rust source files require English module
documentation; follow the repository's `AGENTS.md` for code and documentation
conventions.
