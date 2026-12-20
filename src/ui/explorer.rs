//! Renders the project tree and its Git decorations without mutating documents.
//!
//! The renderer clips the prepared tree snapshot to the current viewport.
//! The explorer toolbar is visible on hover. Project search can also occupy
//! its own pane while the tree is hidden.

use ratatui::{
    layout::Rect,
    style::{Color, Modifier},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::{
        App, Entry, EntryNameAction, FOLDER_ICON, Focus, GitDecoration, NewEntryKind, Overlay,
        file_name, reveal,
    },
    editor::text::{clip_line, display_width_from, visible_graphemes},
    settings::Theme,
};

use super::{Axis, Screen, UiFrame, label, palette::Palette, pane, pane_scrollbar, row, style};

/// Draws the explorer and records its visible tree and scroll targets.
pub(super) fn draw(frame: &mut UiFrame<'_, '_>, app: &mut App, screen: &mut Screen) {
    let palette = frame.palette;
    let base = palette.canvas();
    if !screen.search_pane.is_empty() {
        let language = app.language();
        let title = format!(" {} ", language.text("search-pane-title"));
        let focused = app.focus == Focus::Explorer;
        let border = palette.workbench_border(app.settings.preferences.border_color, focused);
        let block = pane(&title, border, base);
        let body = block.inner(screen.search_pane);
        frame.render_widget(block, screen.search_pane);
        let show_scrollbars = app.show_scrollbars(Focus::Explorer, screen.search_pane);
        super::search::draw(frame, app, screen, body, show_scrollbars);
        return;
    }
    if screen.explorer.is_empty() {
        return;
    }
    let focused = app.focus == Focus::Explorer;
    let show_scrollbars = app.show_scrollbars(Focus::Explorer, screen.explorer);
    let language = app.language();
    let title = format!(" {} ", language.text("explorer-title"));
    let border = palette.workbench_border(app.settings.preferences.border_color, focused);
    let block = pane(&title, border, base);
    let inner = block.inner(screen.explorer);
    frame.render_widget(block, screen.explorer);
    let title_area = draw_toolbar(frame, app, screen.explorer, row(inner, 0), screen);
    let body = Rect::new(
        inner.x,
        inner.y.saturating_add(1),
        inner.width,
        inner.height.saturating_sub(1),
    );
    let Some(explorer) = &mut app.explorer else {
        label(
            frame,
            title_area,
            &language.text("explorer-no-folder"),
            base.fg(palette.muted),
        );
        label(
            frame,
            row(inner, 1),
            &language.text("explorer-open-hint"),
            base.fg(palette.muted),
        );
        return;
    };

    let title = format!(" {FOLDER_ICON}{}", file_name(&explorer.root));
    let folder_icon_color = palette.border(app.settings.preferences.border_color);
    label(frame, title_area, &title, base.add_modifier(Modifier::BOLD));
    if title_area.width >= 2 && title_area.height > 0 {
        frame.buffer_mut()[(title_area.x + 1, title_area.y)].set_fg(folder_icon_color);
    }
    // Show the tree during inline creation so the provisional row stays visible.
    if app.search.open && !matches!(app.overlay, Overlay::EntryName { .. }) {
        super::search::draw(frame, app, screen, body, show_scrollbars);
        return;
    }
    screen.explorer_rows = body;
    let rows = screen.explorer_rows;
    let vertical_space = if rows.width >= 4 { 2 } else { 0 };
    screen.explorer_rows.width -= vertical_space;
    let width = usize::from(screen.explorer_rows.width);
    let left_limit = explorer.content_width.saturating_sub(width);
    let has_horizontal = left_limit > 0 && rows.height >= 2 && width >= 2;
    screen.explorer_left_limit = left_limit;
    screen.explorer_rows.height -= u16::from(has_horizontal);
    explorer.left = explorer.left.min(left_limit);
    let area = screen.explorer_rows;
    let height = usize::from(area.height);
    let preview = match &app.overlay {
        Overlay::EntryName {
            action: EntryNameAction::Create { kind, folder },
            input,
            ..
        } => {
            let name = input.as_str();
            let directory = matches!(kind, NewEntryKind::Folder);
            explorer
                .creation_row(folder, directory, name)
                .map(|mut pending| {
                    let column = display_width_from(&pending.prefix, 0);
                    let name = if name.is_empty() {
                        language.text(kind.title())
                    } else {
                        name.into()
                    };
                    pending.prefix.push_str(&name);
                    (pending, column)
                })
        }
        _ => None,
    };
    let total = explorer.rows.len() + usize::from(preview.is_some());
    // Leave room for the provisional name even when a deep folder's guides
    // would otherwise fill the entire viewport.
    let left = preview.as_ref().map_or(explorer.left, |(_, column)| {
        explorer.left.max(column.saturating_sub(width / 2))
    });
    let last = total.saturating_sub(height.max(1));
    if let Some((pending, _)) = preview.as_ref().filter(|_| height > 0) {
        explorer.top = reveal(explorer.top, pending.index, height).min(last);
        // Return to the actual selection if the provisional entry is cancelled.
        explorer.reveal_selection = true;
    } else {
        explorer.prepare_view(height);
    }
    if show_scrollbars && last > 0 && height >= 2 && vertical_space > 0 {
        screen.explorer_scroll = pane_scrollbar(
            frame,
            Rect::new(area.right(), area.y, 1, area.height),
            Axis::Vertical,
            explorer.top,
            last,
        );
    }
    if show_scrollbars && has_horizontal {
        screen.explorer_horizontal = pane_scrollbar(
            frame,
            Rect::new(area.x, area.bottom(), area.width, 1),
            Axis::Horizontal,
            explorer.left,
            left_limit,
        );
    }
    if total == 0 {
        label(
            frame,
            row(area, 0),
            &language.text("explorer-empty"),
            base.fg(palette.muted),
        );
        return;
    }
    for (line, index) in (explorer.top..total).take(height).enumerate() {
        let row = row(area, line as u16);
        let mut tree_index = index;
        let mut continue_at = None;
        if let Some((pending, _)) = &preview {
            if index == pending.index {
                let text = clip_line(&pending.prefix, left, width);
                label(
                    frame,
                    row,
                    &text,
                    style(palette.muted, palette.bar).add_modifier(Modifier::ITALIC),
                );
                continue;
            }
            if let Some((start, depth)) = pending.continuation
                && (start..pending.index).contains(&index)
            {
                continue_at = Some(depth);
            }
            tree_index -= usize::from(index > pending.index);
        }
        let entry = &explorer.rows[tree_index];
        let selected = focused && tree_index == explorer.selected;
        let decoration = app.git.decoration(&entry.path);
        draw_explorer_entry(
            frame,
            (row, left),
            entry,
            &entry.guides(continue_at),
            selected,
            decoration,
            folder_icon_color,
        );
        // Keep the status visible even when the file name scrolls out of view.
        if vertical_space > 0
            && let Some(change) = decoration
        {
            let foreground = if selected && palette.theme == Theme::Terminal {
                Color::Reset
            } else {
                git_decoration_color(palette, change)
            };
            let badge = if entry.directory {
                "•"
            } else {
                change.badge()
            };
            label(
                frame,
                Rect::new(rows.right() - 1, row.y, 1, 1),
                badge,
                palette.selected_surface(base, selected).fg(foreground),
            );
        }
    }
}

/// Places the hovered toolbar at the right of the header and returns the remaining title area.
fn draw_toolbar(
    frame: &mut UiFrame<'_, '_>,
    app: &App,
    pane: Rect,
    mut header: Rect,
    screen: &mut Screen,
) -> Rect {
    let palette = frame.palette;
    if header.is_empty() || !matches!(app.overlay, Overlay::None) {
        return header;
    }
    let Some(point) = app.pointer.filter(|&point| pane.contains(point)) else {
        return header;
    };
    if app.settings.preferences.hide_explorer || app.explorer.is_none() || header.width < 3 {
        return header;
    }
    let width = if header.width < 12 { 1 } else { 3 };
    let mut button = |symbol, compact, active| {
        header.width -= width;
        let area = Rect::new(header.right(), header.y, width, 1);
        let colors = if active && !area.contains(point) {
            palette.selected_text().add_modifier(Modifier::BOLD)
        } else {
            palette.toolbar_button(area.contains(point))
        };
        label(
            frame,
            area,
            if width == 1 { compact } else { symbol },
            colors,
        );
        area
    };
    let folder = FOLDER_ICON.trim_end();
    let new_folder = format!(" {folder}+");
    screen.explorer_new_folder = button(new_folder.as_str(), folder, false);
    screen.explorer_new_file = button(" +▤", "▤", false);
    screen.explorer_search = button(" ⌕ ", "⌕", app.search.open);
    header
}

/// Renders clipped tree segments, preserving icon and Git colors outside
/// Terminal-theme selections.
fn draw_explorer_entry(
    frame: &mut UiFrame<'_, '_>,
    (area, left): (Rect, usize),
    entry: &Entry,
    guides: &str,
    selected: bool,
    decoration: Option<GitDecoration>,
    folder_icon_color: Color,
) {
    let palette = frame.palette;
    let base = palette.selected_surface(palette.canvas(), selected);
    let terminal_selection = selected && palette.theme == Theme::Terminal;
    let name_color = if terminal_selection {
        Color::Reset
    } else if selected {
        palette.selection_text
    } else {
        decoration.map_or(palette.text, |change| git_decoration_color(palette, change))
    };
    let name_style = base.fg(name_color).add_modifier(if entry.directory {
        Modifier::BOLD
    } else {
        Modifier::empty()
    });
    let tree_style = base.fg(if terminal_selection {
        Color::Reset
    } else if selected {
        palette.muted
    } else {
        palette.tree_guide
    });
    let icon_style = base.fg(if terminal_selection {
        Color::Reset
    } else {
        folder_icon_color
    });
    let name = file_name(&entry.path);
    let mut column = 0_usize;
    let width = usize::from(area.width);
    let mut spans = Vec::with_capacity(3);
    for (text, text_style) in [
        (guides, tree_style),
        (entry.icon(), icon_style),
        (name.as_ref(), name_style),
    ] {
        if column >= left.saturating_add(width) {
            break;
        }
        let clipped: String = visible_graphemes(text, column, left, width)
            .map(|(_, symbol)| symbol)
            .collect();
        if !clipped.is_empty() {
            spans.push(Span::styled(clipped, text_style));
        }
        column += display_width_from(text, column);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)).style(base), area);
}

/// Maps an explorer Git status to its change color.
fn git_decoration_color(palette: &Palette, change: GitDecoration) -> Color {
    match change {
        GitDecoration::Untracked | GitDecoration::Added => palette.added,
        GitDecoration::Modified => palette.warning,
        GitDecoration::Conflict => palette.removed,
    }
}
