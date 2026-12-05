//! Renders the project tree and its Git decorations without mutating documents.
//!
//! The renderer clips the prepared tree snapshot to the current viewport.
//! The sidebar toggle is drawn for both the expanded view and the collapsed
//! strip, even when the tree has no entries.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::{App, Entry, Focus, GitDecoration, OPEN_FOLDER_ICON, file_name},
    editor::text::{display_width_from, visible_graphemes},
    settings::ExplorerSide,
};

use super::{
    Axis, BAR, INK, MUTED, Screen, TERMINAL_STYLE, TEXT, WARNING, border_color, label, pane,
    pane_scrollbar, row, style, workbench_border,
};

const TREE_GUIDE: Color = Color::Rgb(79, 85, 95);

/// Draws the explorer and records its visible tree and scroll targets.
pub(super) fn draw(frame: &mut Frame<'_>, app: &mut App, screen: &mut Screen) {
    if !screen.explorer_rail.is_empty() {
        let border = workbench_border(app.settings.preferences.border_color, false);
        frame.render_widget(pane("", border, TERMINAL_STYLE), screen.explorer_rail);
        return;
    }
    if screen.explorer.is_empty() {
        return;
    }
    let focused = app.focus == Focus::Explorer;
    let show_scrollbars = app.show_scrollbars(Focus::Explorer, screen.explorer);
    let language = app.language();
    let title = format!(" {} ", language.text("explorer-title"));
    let border = workbench_border(app.settings.preferences.border_color, focused);
    let block = pane(&title, border, TERMINAL_STYLE);
    let inner = block.inner(screen.explorer);
    frame.render_widget(block, screen.explorer);
    let mut title_area = row(inner, 0);
    if screen.explorer_toggle.y == title_area.y && !screen.explorer_toggle.is_empty() {
        title_area.width = screen.explorer_toggle.x.saturating_sub(title_area.x);
    }
    screen.explorer_rows = Rect::new(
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
            TERMINAL_STYLE.add_modifier(Modifier::DIM),
        );
        label(
            frame,
            row(inner, 1),
            &language.text("explorer-open-hint"),
            TERMINAL_STYLE.add_modifier(Modifier::DIM),
        );
        return;
    };

    let title = format!(" {OPEN_FOLDER_ICON}{}", file_name(&explorer.root));
    let folder_icon_color = border_color(app.settings.preferences.border_color);
    label(
        frame,
        title_area,
        &title,
        TERMINAL_STYLE.add_modifier(Modifier::BOLD),
    );
    if title_area.width >= 2 && title_area.height > 0 {
        frame.buffer_mut()[(title_area.x + 1, title_area.y)].set_fg(folder_icon_color);
    }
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
    explorer.prepare_view(height);
    let last = explorer.rows.len().saturating_sub(height.max(1));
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
    if explorer.rows.is_empty() {
        label(
            frame,
            row(area, 0),
            &language.text("explorer-empty"),
            TERMINAL_STYLE.add_modifier(Modifier::DIM),
        );
        return;
    }
    for (line, entry) in explorer
        .rows
        .iter()
        .skip(explorer.top)
        .take(height)
        .enumerate()
    {
        let selected = focused && explorer.top + line == explorer.selected;
        let row = row(area, line as u16);
        let decoration = app.git.decoration(&entry.path);
        draw_explorer_entry(
            frame,
            row,
            entry,
            explorer.left,
            selected,
            decoration,
            folder_icon_color,
        );
        // Keep the status visible even when the file name scrolls out of view.
        if vertical_space > 0
            && let Some(change) = decoration
        {
            let foreground = git_decoration_color(change);
            let badge = if entry.directory {
                "•"
            } else {
                change.badge()
            };
            label(
                frame,
                Rect::new(rows.right() - 1, row.y, 1, 1),
                badge,
                TERMINAL_STYLE
                    .fg(foreground)
                    .bg(if selected { BAR } else { Color::Reset }),
            );
        }
    }
}

/// Anchors the toggle in the header row above the tree's vertical track.
pub(super) fn toggle_area(sidebar: Rect) -> Rect {
    let width = sidebar.width.saturating_sub(2).min(3);
    if width == 0 || sidebar.height < 3 {
        return Rect::ZERO;
    }
    Rect::new(sidebar.right() - 1 - width, sidebar.y + 1, width, 1)
}

/// Draws the shared sidebar button on the explorer header, rail, or expanded Git toolbar.
pub(super) fn draw_toggle(frame: &mut Frame<'_>, app: &App, screen: &Screen) {
    let area = screen.explorer_toggle;
    if area.is_empty() {
        return;
    }
    let symbol = match (
        app.settings.preferences.explorer_side,
        app.explorer_collapsed,
    ) {
        (ExplorerSide::Left, false) | (ExplorerSide::Right, true) => "‹",
        (ExplorerSide::Left, true) | (ExplorerSide::Right, false) => "›",
    };
    let text = if area.width == 3 {
        format!(" {symbol} ")
    } else {
        symbol.to_owned()
    };
    let colors = if app.pointer.is_some_and(|point| area.contains(point)) {
        style(INK, MUTED)
    } else {
        style(TEXT, BAR)
    };
    label(frame, area, &text, colors);
}

/// Renders clipped tree segments separately so guides, icons, and Git colors stay distinct.
fn draw_explorer_entry(
    frame: &mut Frame<'_>,
    area: Rect,
    entry: &Entry,
    left: usize,
    selected: bool,
    decoration: Option<GitDecoration>,
    folder_icon_color: Color,
) {
    let background = if selected { BAR } else { Color::Reset };
    let base = TERMINAL_STYLE.bg(background);
    let name_color = decoration.map_or(
        if selected { TEXT } else { Color::Reset },
        git_decoration_color,
    );
    let name_style = base.fg(name_color).add_modifier(if entry.directory {
        Modifier::BOLD
    } else {
        Modifier::empty()
    });
    let tree_style = base.fg(if selected { MUTED } else { TREE_GUIDE });
    let marker_style = base.fg(MUTED);
    let icon_style = base.fg(folder_icon_color);
    let prefix = entry.tree_prefix();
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
fn git_decoration_color(change: GitDecoration) -> Color {
    match change {
        GitDecoration::Untracked | GitDecoration::Added => Color::Rgb(115, 201, 145),
        GitDecoration::Modified => WARNING,
        GitDecoration::Conflict => Color::Rgb(241, 130, 130),
    }
}
