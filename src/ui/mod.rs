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
mod screen;
mod scrollbar;
mod shortcuts;
mod source_control;
mod status;
mod text;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    widgets::{Block, Paragraph},
};

use crate::{
    app::{App, Overlay},
    editor::text::{clip_line, display_width},
    settings::{BorderColor, ExplorerSide},
};
use dialogs::{buttons, dialog, popup, popup_content, settings_dialog};
pub(crate) use editor::{MIN_SPLIT_EDITOR_WIDTH, MarkdownAnchor, MarkdownPreview};
use screen::{ConsoleGridTarget, EditingTarget, EditorViewTarget, GeneralTarget, TabTarget};
pub(crate) use screen::{Panel, Screen};
pub(crate) use scrollbar::{Axis, ScrollTarget};

// Use the terminal's default colors on the workbench, including its background
// images or transparency. Popups and selected controls supply their own colors.
const TERMINAL_STYLE: Style = Style::new().fg(Color::Reset).bg(Color::Reset);
const INK: Color = Color::Rgb(0, 0, 0);
const PANE: Color = Color::Rgb(14, 14, 14);
const BAR: Color = Color::Rgb(28, 28, 28);
const TEXT: Color = Color::Rgb(232, 232, 232);
const MUTED: Color = Color::Rgb(170, 170, 170);
const ACCENT: Color = Color::Rgb(218, 218, 218);
const WARNING: Color = Color::Rgb(245, 192, 101);
const SCROLL_THUMB: Color = Color::Rgb(130, 130, 130);
const SCROLL_TRACK: Color = Color::Rgb(74, 74, 74);
const MIN_EXPLORER_WIDTH: u16 = 10;
const EXPLORER_RAIL_WIDTH: u16 = 5;
const MIN_EDITOR_WIDTH: u16 = 16;
/// Minimum terminal width, in cells, for each side of a split session.
pub(crate) const MIN_CONSOLE_GRID_WIDTH: u16 = 5;

/// Draws the workbench, then layers the current menu or dialog above it.
///
/// Set `show_divider_hint` when the terminal cannot show a native resize pointer.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App, show_divider_hint: bool) -> Screen {
    let bounds = frame.area();
    let language = app.language();
    let border = border_color(app.settings.preferences.border_color);
    frame.render_widget(Block::default().style(TERMINAL_STYLE), bounds);
    let topbar_height = if bounds.height >= 5 { 3 } else { 1 };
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
    let resizable =
        !app.explorer_collapsed && workbench.width >= MIN_EXPLORER_WIDTH + MIN_EDITOR_WIDTH + 2;
    let explorer_width = if app.explorer_collapsed {
        EXPLORER_RAIL_WIDTH.min(workbench.width.saturating_sub(1))
    } else if resizable {
        let width = app.explorer_width.unwrap_or(default_explorer_width);
        clamp_explorer_width(i32::from(width), workbench.width)
    } else {
        default_explorer_width
    };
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
    let (explorer, git_panel) = if app.explorer_collapsed {
        (Rect::ZERO, Rect::ZERO)
    } else {
        split_panel(sidebar, app.git.visible, app.git.expanded, app.git.height)
    };
    let (editor, terminal_panel) =
        split_panel(editor, app.consoles.visible, false, app.consoles.height);
    let mut screen = Screen {
        explorer,
        explorer_rail: if app.explorer_collapsed {
            sidebar
        } else {
            Rect::ZERO
        },
        explorer_toggle: explorer::toggle_area(sidebar),
        editor,
        pane_divider: if resizable {
            Rect::new(divider_x - 1, workbench.y, 2, workbench.height)
        } else {
            Rect::ZERO
        },
        terminal_panel,
        console_grid_divider: panel_divider(editor, terminal_panel),
        git_panel,
        git_divider: if app.git.expanded {
            Rect::ZERO
        } else {
            panel_divider(explorer, git_panel)
        },
        ..Screen::default()
    };

    menus::bar(frame, topbar, language, &app.overlay, border, &mut screen);
    explorer::draw(frame, app, &mut screen);
    editor::draw(frame, app, &mut screen);
    consoles::draw(frame, app, &mut screen);
    source_control::draw(frame, app, &mut screen);
    explorer::draw_toggle(frame, app, &screen);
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
fn split_panel(area: Rect, visible: bool, expanded: bool, requested: Option<u16>) -> (Rect, Rect) {
    if !visible || area.is_empty() {
        return (area, Rect::ZERO);
    }
    let height = if expanded {
        area.height
    } else {
        let max = area.height.saturating_sub(3);
        requested.unwrap_or(area.height / 2).clamp(max.min(5), max)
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
    frame: &mut Frame<'_>,
    area: Rect,
    items: impl IntoIterator<Item = (A, impl AsRef<str>)>,
    targets: &mut Vec<(A, Rect)>,
) {
    let mut x = area.x;
    for (action, title) in items {
        let title = title.as_ref();
        let width = (display_width(title) as u16).min(area.right() - x);
        if width == 0 || area.height == 0 {
            break;
        }
        let button = Rect::new(x, area.y, width, 1);
        label(frame, button, title, style(TEXT, BAR));
        targets.push((action, button));
        x += width;
    }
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
    frame: &mut Frame<'_>,
    area: Rect,
    axis: Axis,
    origin: usize,
    last: usize,
) -> ScrollTarget {
    scrollbar::draw(
        frame,
        area,
        axis,
        origin,
        last,
        TERMINAL_STYLE.fg(SCROLL_THUMB),
        TERMINAL_STYLE.fg(SCROLL_TRACK),
    )
}

fn pane(title: &str, border: Style, base: Style) -> Block<'_> {
    Block::bordered()
        .title(title)
        .border_style(border)
        .style(base)
}

fn workbench_border(color: BorderColor, focused: bool) -> Style {
    let border = Style::new().fg(border_color(color));
    if focused {
        border
    } else {
        border.add_modifier(Modifier::DIM)
    }
}

fn border_color(color: BorderColor) -> Color {
    match color {
        BorderColor::Gray => ACCENT,
        BorderColor::Pink => Color::Rgb(244, 155, 204),
        BorderColor::Green => Color::Rgb(132, 219, 150),
        BorderColor::Red => Color::Rgb(244, 119, 119),
        BorderColor::Blue => Color::Rgb(121, 177, 250),
        BorderColor::Purple => Color::Rgb(190, 149, 249),
        BorderColor::Orange => Color::Rgb(247, 163, 98),
        BorderColor::Yellow => Color::Rgb(246, 214, 113),
        BorderColor::Cyan => Color::Rgb(105, 215, 222),
    }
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
