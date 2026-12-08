# Editor

Flower edits UTF-8 text files up to 8 MiB and preserves their existing line
endings when saving. Use **File > Open File** or `Ctrl+O`; save the active file
with `Ctrl+S` or all modified files with `Ctrl+Shift+S`.

## Editing and navigation

| Shortcut | Action |
| --- | --- |
| Arrow keys | Move the caret. |
| `Home` / `End` | Move to the start / end of a line. |
| `Ctrl+Home` / `Ctrl+End` | Move to the start / end of the document. |
| `Page Up` / `Page Down` | Move by a page. |
| `Ctrl+Left` / `Ctrl+Right` | Move by word. |
| `Ctrl+A` | Select all. |
| `Shift+Arrow keys` | Extend the selection. |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo. `Ctrl+Shift+Z` also redoes. |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste. |
| `Tab` / `Enter` | Indent / insert a line break. |

Click in the editor to place the caret; drag to select text, or Shift-click to
extend a selection. Use the mouse wheel or scrollbar to scroll. Drag the
Explorer/editor divider to resize those panes.

**Settings > Editing** controls visual line wrapping, line numbers, indentation
guides, and automatic matching of brackets and quotes. Wrapping, line numbers,
and guides affect only the display. In supported source files, typing an opening
delimiter inserts its match; typing an existing closing delimiter moves past
it.

## Find in the current document

Press `Ctrl+F` to open the search box in the upper-right corner of the active
editor pane. It searches the text in memory, including unsaved changes. A
single-line selection is used as the initial query.

Use `Enter` and `Shift+Enter` or the arrow buttons to move through matches.
**Aa** (`Alt+C`) matches case, and **ab** (`Alt+W`) matches whole words.
Press `Esc` to close the box and return to the selected occurrence.
Use `Ctrl+Shift+F` to search across the project instead.

## Tabs and split views

Use `F7` / `F8` to switch tabs. `Ctrl+W` closes the active tab and
`Ctrl+Shift+F4` closes all tabs; Flower asks before discarding unsaved changes.
Click the split-view control in the editor toolbar to open a second view. The
two views have independent active files and scroll positions.

## Markdown preview

For Markdown files up to 512 KiB, `F9` toggles between source and preview.
`Shift+F9` shows the preview beside the source. Scroll either pane to keep both
on the same part of the document. The preview follows unsaved edits and
supports common Markdown elements, including headings, lists, task lists,
tables, and code blocks.

## Syntax and external changes

Flower detects syntax from file names, extensions, or recognized first lines.
Large files keep their syntax label but skip highlighting. Unknown formats
open as plain text.

The Explorer and active file are checked for external changes while Flower is
open. Clean buffers reload automatically. If a file changes while it has
unsaved edits, Flower keeps the edits in memory and prevents a conflicting save.
