//! Renders the workbench and returns the hit targets for the current frame.
//!
//! Layout and input share the same rectangles, including when terminals are
//! resized or the explorer, tab strip, and editor are scrolled. Overlays are
//! drawn over the panes and take precedence over their input targets.

mod consoles;
mod dialogs;
mod editing;
mod editor;
mod explorer;
mod general;
mod menus;
mod palette;
mod screen;
mod scrollbar;
mod search;
mod shortcuts;
mod source_control;
mod status;
mod text;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    widgets::{Block, Paragraph},
};

use crate::{
    app::{App, Overlay},
    editor::text::{clip_line, display_width},
    settings::ExplorerSide,
};
use dialogs::{buttons, dialog, popup, popup_content, settings_dialog};
pub(crate) use editor::{MIN_SPLIT_EDITOR_WIDTH, MarkdownAnchor, MarkdownPreview};
use palette::UiFrame;
use screen::{ConsoleGridTarget, EditingTarget, EditorViewTarget, GeneralTarget, TabTarget};
pub(crate) use screen::{ImageTarget, Panel, Screen};
pub(crate) use scrollbar::{Axis, ScrollTarget};

const MIN_EXPLORER_WIDTH: u16 = 10;
const MIN_EDITOR_WIDTH: u16 = 16;
/// Minimum split width including its scrollbar, preserving 24 PTY columns.
pub(crate) const MIN_CONSOLE_GRID_WIDTH: u16 = 25;

/// Draws the workbench, then layers the current menu or dialog above it.
///
/// Set `show_divider_hint` when the terminal cannot show a native resize pointer.
pub(crate) fn draw(
    frame: &mut Frame<'_>,
    app: &mut App,
    show_divider_hint: bool,
    native_images: bool,
) -> Screen {
    let theme = match &app.overlay {
        Overlay::General(draft) => draft.preferences.theme,
        _ => app.settings.preferences.theme,
    };
    draw_workbench(
        &mut UiFrame::new(frame, theme),
        app,
        show_divider_hint,
        native_images,
    )
}

fn draw_workbench(
    frame: &mut UiFrame<'_, '_>,
    app: &mut App,
    show_divider_hint: bool,
    native_images: bool,
) -> Screen {
    let bounds = frame.area();
    let language = app.language();
    let palette = frame.palette;
    let border = palette.border(app.settings.preferences.border_color);
    frame.render_widget(Block::default().style(palette.canvas()), bounds);
    let menu_height = if bounds.height >= 5 { 3 } else { 1 };
    let topbar_height = app.menu_height(menu_height);
    let [topbar, workbench, footer] = Layout::vertical([
        Constraint::Length(topbar_height),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(bounds);
    let default_explorer_width = if workbench.width >= 54 {
        (workbench.width / 4).clamp(20, 36)
    } else {
        workbench.width / 3
    };
    let can_resize = workbench.width >= MIN_EXPLORER_WIDTH + MIN_EDITOR_WIDTH + 2;
    let full_width = if can_resize {
        let width = app.explorer_width.unwrap_or(default_explorer_width);
        clamp_explorer_width(i32::from(width), workbench.width)
    } else {
        default_explorer_width
    };
    let search_only = app.settings.preferences.hide_explorer && app.search.open;
    let explorer_width = if search_only {
        full_width
    } else {
        app.sidebar_extent(full_width)
    };
    let resizable = can_resize && explorer_width > 0 && explorer_width == full_width;
    let [sidebar, editor] = match app.settings.preferences.explorer_side {
        ExplorerSide::Left => {
            Layout::horizontal([Constraint::Length(explorer_width), Constraint::Min(0)])
                .areas(workbench)
        }
        ExplorerSide::Right => {
            let [editor, sidebar] =
                Layout::horizontal([Constraint::Min(0), Constraint::Length(explorer_width)])
                    .areas(workbench);
            [sidebar, editor]
        }
    };
    let divider_x = match app.settings.preferences.explorer_side {
        ExplorerSide::Left => sidebar.right(),
        ExplorerSide::Right => sidebar.x,
    };
    let git_expanded = app.git.expanded && !app.search.open;
    let (explorer, git_panel) = split_panel(
        sidebar,
        app.git.visible && !search_only,
        git_expanded,
        app.git.height,
        (sidebar.height / 2).max(5),
    );
    let (editor, terminal_panel) = split_panel(
        editor,
        app.consoles.visible,
        false,
        app.consoles.height,
        // Four rows leave room for the borders, toolbar, and one shell row.
        (editor.height / 3).max(4),
    );
    let mut screen = Screen {
        native_images,
        topbar,
        menu_reveal_area: Rect::new(
            bounds.x,
            bounds.y,
            bounds.width,
            menu_height.min(bounds.height),
        ),
        explorer: if search_only { Rect::ZERO } else { explorer },
        search_pane: if search_only { explorer } else { Rect::ZERO },
        editor,
        pane_divider: if resizable {
            Rect::new(divider_x - 1, workbench.y, 2, workbench.height)
        } else {
            Rect::ZERO
        },
        terminal_panel,
        console_grid_divider: panel_divider(editor, terminal_panel),
        git_panel,
        git_divider: if git_expanded || (app.settings.preferences.hide_explorer && !search_only) {
            Rect::ZERO
        } else {
            panel_divider(explorer, git_panel)
        },
        ..Screen::default()
    };

    if !topbar.is_empty() {
        menus::bar(frame, topbar, language, &app.overlay, border, &mut screen);
    }
    explorer::draw(frame, app, &mut screen);
    editor::draw(frame, app, &mut screen);
    consoles::draw(frame, app, &mut screen);
    source_control::draw(frame, app, &mut screen);
    if let Some(point) = app.divider_pointer(screen.pane_divider) {
        screen.resize_pointer = true;
        let highlight = Style::new()
            .fg(border)
            .add_modifier(Modifier::BOLD)
            .remove_modifier(Modifier::DIM);
        // Emphasize the shared edge without adding another column to either panel.
        for y in workbench.y + 1..workbench.bottom().saturating_sub(1) {
            for x in screen.pane_divider.left()..screen.pane_divider.right() {
                frame.buffer_mut()[(x, y)].set_style(highlight);
            }
        }
        if show_divider_hint {
            // Windows Terminal does not support changing the native pointer via OSC 22.
            frame.buffer_mut()[(point.x, point.y)]
                .set_symbol("↔")
                .set_style(highlight);
        }
    }
    if let Some(point) = app.divider_pointer(screen.editor_split_divider) {
        screen.resize_pointer = true;
        let highlight = Style::new()
            .fg(border)
            .add_modifier(Modifier::BOLD)
            .remove_modifier(Modifier::DIM);
        for y in screen.editor_split_divider.top()..screen.editor_split_divider.bottom() {
            frame.buffer_mut()[(point.x, y)].set_style(highlight);
        }
        if show_divider_hint {
            frame.buffer_mut()[(point.x, point.y)]
                .set_symbol("↔")
                .set_style(highlight);
        }
    }
    if let Some(point) = app.divider_pointer(screen.console_split_divider) {
        screen.resize_pointer = true;
        let highlight = Style::new()
            .fg(border)
            .add_modifier(Modifier::BOLD)
            .remove_modifier(Modifier::DIM);
        for y in screen.console_split_divider.top()..screen.console_split_divider.bottom() {
            frame.buffer_mut()[(point.x, y)].set_style(highlight);
        }
        if show_divider_hint {
            frame.buffer_mut()[(point.x, point.y)]
                .set_symbol("↔")
                .set_style(highlight);
        }
    }
    if matches!(app.overlay, Overlay::None)
        && let Some(point) = app.pointer
        && let Some((panel, _, _)) = screen.panel_divider_at(point)
    {
        let divider = match panel {
            Panel::Terminal => screen.console_grid_divider,
            Panel::Git => screen.git_divider,
        };
        let highlight = Style::new()
            .fg(border)
            .add_modifier(Modifier::BOLD)
            .remove_modifier(Modifier::DIM);
        for x in divider.left().saturating_add(1)..divider.right().saturating_sub(1) {
            let cell = &mut frame.buffer_mut()[(x, point.y)];
            // Keep the title readable when the pointer is on the divider.
            if cell.symbol() == "─" {
                cell.set_style(highlight);
                if x == point.x {
                    cell.set_symbol("↕");
                }
            }
        }
    }
    status::draw(frame, app, footer);
    editor::draw_completion(frame, app, &screen);
    source_control::draw_commit_tooltip(frame, app, &mut screen, border);
    screen
        .image_views
        .retain(|target| !target.area.intersects(screen.git_tooltip_area));

    dialogs::draw(frame, app, border, &mut screen);
    screen
}

/// Covers both adjacent borders between vertically stacked panels.
fn panel_divider(upper: Rect, lower: Rect) -> Rect {
    if upper.is_empty() || lower.is_empty() {
        return Rect::ZERO;
    }
    Rect::new(lower.x, lower.y.saturating_sub(1), lower.width, 2)
}

/// Keeps enough rows for both panes unless the user expands the lower one.
fn split_panel(
    area: Rect,
    visible: bool,
    expanded: bool,
    requested: Option<u16>,
    default_height: u16,
) -> (Rect, Rect) {
    if !visible || area.is_empty() {
        return (area, Rect::ZERO);
    }
    let height = if expanded {
        area.height
    } else {
        let max = area.height.saturating_sub(3);
        requested.map_or(default_height.min(max), |height| {
            height.clamp(max.min(5), max)
        })
    };
    let upper = Rect {
        height: area.height - height,
        ..area
    };
    let lower = Rect {
        y: upper.bottom(),
        height,
        ..area
    };
    (upper, lower)
}

fn buttons_in_row<A: Copy>(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    items: impl IntoIterator<Item = (A, impl AsRef<str>)>,
    targets: &mut Vec<(A, Rect)>,
) {
    let palette = frame.palette;
    let mut x = area.x;
    for (action, title) in items {
        let title = title.as_ref();
        let width = (display_width(title) as u16).min(area.right() - x);
        if width == 0 || area.height == 0 {
            break;
        }
        let button = Rect::new(x, area.y, width, 1);
        label(frame, button, title, style(palette.text, palette.bar));
        targets.push((action, button));
        x += width;
    }
}

/// Places single-cell icons right to left, prioritizing the first buttons in
/// a narrow toolbar. Returns the space available for a label or hover hint.
fn toolbar_icons<A: Copy>(
    frame: &mut UiFrame<'_, '_>,
    mut area: Rect,
    pointer: Option<Position>,
    actions: &[(A, &str)],
    targets: &mut Vec<(A, Rect)>,
) -> Rect {
    let palette = frame.palette;
    let count = actions.iter().filter(|(_, icon)| !icon.is_empty()).count();
    let width = if usize::from(area.width) >= count * 3 + 12 {
        3
    } else {
        1
    };
    for &(action, icon) in actions.iter().filter(|(_, icon)| !icon.is_empty()) {
        if area.height == 0 || area.width < width {
            break;
        }
        area.width -= width;
        let button = Rect::new(area.right(), area.y, width, 1);
        let text = format!("{icon:^width$}", width = usize::from(width));
        let hovered = pointer.is_some_and(|point| button.contains(point));
        label(frame, button, &text, palette.toolbar_button(hovered));
        targets.push((action, button));
    }
    area
}

/// Constrains an explorer resize while leaving room for both panes.
pub(crate) fn clamp_explorer_width(width: i32, workbench_width: u16) -> u16 {
    width.clamp(
        i32::from(MIN_EXPLORER_WIDTH),
        i32::from(
            workbench_width
                .saturating_sub(MIN_EDITOR_WIDTH)
                .max(MIN_EXPLORER_WIDTH),
        ),
    ) as u16
}

fn pane_scrollbar(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    axis: Axis,
    origin: usize,
    last: usize,
) -> ScrollTarget {
    let palette = frame.palette;
    scrollbar::draw(
        frame,
        area,
        axis,
        origin,
        last,
        palette.canvas().fg(palette.scroll_thumb),
        palette.canvas().fg(palette.scroll_track),
    )
}

fn pane(title: &str, border: Style, base: Style) -> Block<'_> {
    Block::bordered()
        .title(title)
        .border_style(border)
        .style(base)
}

fn row(area: Rect, index: u16) -> Rect {
    Rect::new(
        area.x,
        area.y.saturating_add(index),
        area.width,
        u16::from(index < area.height),
    )
}

fn style(foreground: Color, background: Color) -> Style {
    Style::new().fg(foreground).bg(background)
}

/// Clips untrusted filenames and status text before they reach the terminal.
fn label(frame: &mut Frame<'_>, area: Rect, text: &str, style: Style) {
    if area.height > 0 {
        frame.render_widget(
            Paragraph::new(clip_line(text, 0, usize::from(area.width))).style(style),
            area,
        );
    }
}
