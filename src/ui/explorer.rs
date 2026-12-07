//! Renders the project tree and its Git decorations without mutating documents.
//!
//! The renderer clips the prepared tree snapshot to the current viewport.
//! The explorer toolbar is visible on hover. The collapsed strip only offers
//! the control to reopen the sidebar.

use ratatui::{
    layout::Rect,
    style::{Color, Modifier},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::{
        App, Entry, EntryNameAction, Focus, GitDecoration, NewEntryKind, OPEN_FOLDER_ICON, Overlay,
        file_name, reveal,
    },
    editor::text::{clip_line, display_width_from, visible_graphemes},
    settings::ExplorerSide,
};

use super::{Axis, Screen, UiFrame, label, palette::Palette, pane, pane_scrollbar, row, style};

/// Draws the explorer and records its visible tree and scroll targets.
pub(super) fn draw(frame: &mut UiFrame<'_, '_>, app: &mut App, screen: &mut Screen) {
    let palette = frame.palette;
    let base = palette.canvas();
    if !screen.explorer_rail.is_empty() {
        let border = palette.workbench_border(app.settings.preferences.border_color, false);
        let block = pane("", border, base);
        let header = row(block.inner(screen.explorer_rail), 0);
        frame.render_widget(block, screen.explorer_rail);
        draw_toolbar(frame, app, screen.explorer_rail, header, screen);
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

    let title = format!(" {OPEN_FOLDER_ICON}{}", file_name(&explorer.root));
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
                .map(|(index, depth)| {
                    let (chevron, icon) = Entry::markers_for(directory, false);
                    let mut text = format!("{}{chevron}{icon}", Entry::tree_prefix(depth));
                    let column = display_width_from(&text, 0);
                    let name = if name.is_empty() {
                        language.text(kind.title())
                    } else {
                        name.into()
                    };
                    text.push_str(&name);
                    (index, text, column)
                })
        }
        _ => None,
    };
    let total = explorer.rows.len() + usize::from(preview.is_some());
    // Leave room for the provisional name even when a deep folder's guides
    // would otherwise fill the entire viewport.
    let left = preview.as_ref().map_or(explorer.left, |(_, _, column)| {
        explorer.left.max(column.saturating_sub(width / 2))
    });
    let last = total.saturating_sub(height.max(1));
    if let Some((index, ..)) = preview.as_ref().filter(|_| height > 0) {
        explorer.top = reveal(explorer.top, *index, height).min(last);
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
        if let Some((preview_row, text, _)) = &preview {
            if index == *preview_row {
                let text = clip_line(text, left, width);
                label(
                    frame,
                    row,
                    &text,
                    style(palette.muted, palette.bar).add_modifier(Modifier::ITALIC),
                );
                continue;
            }
            tree_index -= usize::from(index > *preview_row);
        }
        let entry = &explorer.rows[tree_index];
        let selected = focused && tree_index == explorer.selected;
        let decoration = app.git.decoration(&entry.path);
        draw_explorer_entry(
            frame,
            row,
            entry,
            left,
            selected,
            decoration,
            folder_icon_color,
        );
        // Keep the status visible even when the file name scrolls out of view.
        if vertical_space > 0
            && let Some(change) = decoration
        {
            let foreground = git_decoration_color(palette, change);
            let badge = if entry.directory {
                "•"
            } else {
                change.badge()
            };
            label(
                frame,
                Rect::new(rows.right() - 1, row.y, 1, 1),
                badge,
                base.fg(foreground).bg(if selected {
                    palette.bar
                } else {
                    palette.background
                }),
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
    let has_creation = !app.explorer_collapsed && app.explorer.is_some();
    let width = if has_creation && header.width < 12 {
        1
    } else {
        header.width.min(3)
    };
    let (symbol, compact) = match (
        app.settings.preferences.explorer_side,
        app.explorer_collapsed,
    ) {
        (ExplorerSide::Left, false) | (ExplorerSide::Right, true) => (" ‹ ", "‹"),
        (ExplorerSide::Left, true) | (ExplorerSide::Right, false) => (" › ", "›"),
    };
    let can_create = has_creation && header.width >= width * 4;
    let mut button = |symbol, compact, active| {
        header.width -= width;
        let area = Rect::new(header.right(), header.y, width, 1);
        let colors = if area.contains(point) {
            style(palette.ink, palette.muted)
        } else if active {
            style(palette.text, palette.selection).add_modifier(Modifier::BOLD)
        } else {
            style(palette.text, palette.bar)
        };
        label(
            frame,
            area,
            if width == 1 { compact } else { symbol },
            colors,
        );
        area
    };
    screen.explorer_toggle = button(symbol, compact, false);
    if can_create {
        screen.explorer_new_folder = button(" 🗀+", "🗀", false);
        screen.explorer_new_file = button(" ▤+", "▤", false);
        screen.explorer_search = button(" ⌕ ", "⌕", app.search.open);
    }
    header
}

/// Renders clipped tree segments separately so guides, icons, and Git colors stay distinct.
fn draw_explorer_entry(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    entry: &Entry,
    left: usize,
    selected: bool,
    decoration: Option<GitDecoration>,
    folder_icon_color: Color,
) {
    let palette = frame.palette;
    let background = if selected {
        palette.bar
    } else {
        palette.background
    };
    let base = palette.canvas().bg(background);
    let name_color =
        decoration.map_or(palette.text, |change| git_decoration_color(palette, change));
    let name_style = base.fg(name_color).add_modifier(if entry.directory {
        Modifier::BOLD
    } else {
        Modifier::empty()
    });
    let tree_style = base.fg(if selected {
        palette.muted
    } else {
        palette.tree_guide
    });
    let marker_style = base.fg(palette.muted);
    let icon_style = base.fg(folder_icon_color);
    let prefix = Entry::tree_prefix(entry.depth);
    let (chevron, icon) = entry.markers();
    let name = file_name(&entry.path);
    let mut column = 0_usize;
    let width = usize::from(area.width);
    let mut spans = Vec::with_capacity(4);
    for (text, text_style) in [
        (prefix.as_str(), tree_style),
        (chevron, marker_style),
        (icon, icon_style),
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
