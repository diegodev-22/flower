//! Renders terminal grids and the session list inside the editor column.
//!
//! Only the selected terminal group is drawn, but the list includes every
//! session. Each visible grid has its own scrollbar and mouse target.

use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::Modifier,
};

use crate::app::{App, ConsoleAction, Consoles, Focus, Overlay};
use crate::editor::text::display_width;
use crate::i18n::Language;

use super::{
    Axis, ConsoleGridTarget, MIN_CONSOLE_GRID_WIDTH, Screen, UiFrame, label, pane, pane_scrollbar,
    row, style, toolbar_icons,
};

pub(super) fn draw(frame: &mut UiFrame<'_, '_>, app: &mut App, screen: &mut Screen) {
    let palette = frame.palette;
    let area = screen.terminal_panel;
    if area.is_empty() {
        return;
    }
    let language = app.language();
    let focused = app.focus == Focus::Terminal && matches!(app.overlay, Overlay::None);
    let border = palette.workbench_border(app.settings.preferences.border_color, focused);
    let title = format!(" {} ", language.text("terminal-title"));
    let block = pane(&title, border, palette.canvas());
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [header, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(inner);
    let pointer = app.pointer.filter(|_| matches!(app.overlay, Overlay::None));
    let hint = toolbar_icons(
        frame,
        header,
        pointer,
        &[
            (ConsoleAction::Toggle, "−"),
            (ConsoleAction::Split, "◫"),
            (ConsoleAction::New, "+"),
        ],
        &mut screen.console_buttons,
    );
    if let Some(point) = pointer
        && let Some((action, _)) = screen
            .console_buttons
            .iter()
            .find(|(_, area)| area.contains(point))
    {
        label(
            frame,
            hint,
            &language.text(action.label()),
            palette.canvas().fg(palette.muted),
        );
    }
    if body.is_empty() {
        return;
    }
    let consoles = &app.consoles;
    let list_width = session_list_width(consoles, body.width, language);
    let (grids, list_divider, list) = if list_width == 0 {
        (body, Rect::ZERO, Rect::ZERO)
    } else {
        let [grids, divider, list] = Layout::horizontal([
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(list_width),
        ])
        .areas(body);
        (grids, divider, list)
    };
    screen.console_list_divider = if list_width == 0 {
        Rect::ZERO
    } else {
        Rect::new(list_divider.x, inner.y, 1, inner.height)
    };
    screen.console_list = list;
    for y in screen.console_list_divider.top()..screen.console_list_divider.bottom() {
        label(
            frame,
            row(screen.console_list_divider, y - inner.y),
            "│",
            border,
        );
    }
    let consoles = &mut app.consoles;
    consoles.scroll_list(0, list.height);
    for (line, (index, session)) in consoles
        .sessions
        .iter()
        .enumerate()
        .skip(consoles.list_top)
        .take(usize::from(list.height))
        .enumerate()
    {
        let area = row(list, line as u16);
        let marker = if session.console.exit.is_some() {
            "○ "
        } else {
            ""
        };
        let title = format!("{marker}{} {}", session.number, session.name(language));
        let split_marker = if consoles.is_split_session(index) {
            "◫"
        } else {
            ""
        };
        let split_marker_width = display_width(split_marker) as u16;
        let select_width =
            session_button_width(&title, list.width.saturating_sub(split_marker_width));
        let close_width = u16::from(split_marker_width.saturating_add(select_width) < list.width);
        let [split, select, close, _] = Layout::horizontal([
            Constraint::Length(split_marker_width),
            Constraint::Length(select_width),
            Constraint::Length(close_width),
            Constraint::Min(0),
        ])
        .areas(area);
        if !split.is_empty() {
            label(
                frame,
                split,
                split_marker,
                style(palette.muted, palette.bar),
            );
        }
        let selection = if index == consoles.active {
            palette.border_button(palette.border(app.settings.preferences.border_color))
        } else {
            style(palette.muted, palette.bar)
        };
        label(frame, select, &format!(" {title} "), selection);
        if !close.is_empty() {
            label(
                frame,
                close,
                "×",
                palette.toolbar_button(pointer.is_some_and(|point| close.contains(point))),
            );
        }
        screen.console_buttons.extend([
            (ConsoleAction::Select(index), select),
            (ConsoleAction::Close(index), close),
        ]);
    }
    let indices: Vec<_> = consoles.visible_sessions().collect();
    let areas = if indices.len() == 2 && grids.width > MIN_CONSOLE_GRID_WIDTH * 2 {
        let available = grids.width - 1;
        let maximum = available - MIN_CONSOLE_GRID_WIDTH;
        let left_width = consoles
            .split_width
            .unwrap_or(available / 2)
            .clamp(MIN_CONSOLE_GRID_WIDTH, maximum);
        let [left, seam, right] = Layout::horizontal([
            Constraint::Length(left_width),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(grids);
        screen.console_split_divider = Rect::new(seam.x, inner.y, 1, inner.height);
        for y in screen.console_split_divider.top()..screen.console_split_divider.bottom() {
            label(
                frame,
                row(screen.console_split_divider, y - inner.y),
                "│",
                border,
            );
        }
        vec![(indices[0], left), (indices[1], right)]
    } else {
        vec![(consoles.active, grids)]
    };
    for (index, area) in areas {
        if area.is_empty() {
            continue;
        }
        let active = index == consoles.active;
        let Some(session) = consoles.sessions.get_mut(index) else {
            continue;
        };
        // Keep the PTY width stable when history first appears or is cleared.
        let reserve_scroll = area.width > 1 && area.height > 1;
        let grid_area = Rect {
            width: area.width - u16::from(reserve_scroll),
            ..area
        };
        session.console.resize(grid_area.height, grid_area.width);
        let terminal = session.console.screen();
        let history = terminal.scrollback_len();
        let scroll = if reserve_scroll && history > 0 {
            pane_scrollbar(
                frame,
                Rect::new(grid_area.right(), area.y, 1, area.height),
                Axis::Vertical,
                history.saturating_sub(terminal.scrollback()),
                history,
            )
        } else {
            Default::default()
        };
        screen.console_grids.push(ConsoleGridTarget {
            index,
            area,
            cells: grid_area,
            scroll,
        });
        let area = grid_area;
        for y in 0..area.height {
            for x in 0..area.width {
                if let Some(cell) = terminal.cell(y, x) {
                    let output = &mut frame.buffer_mut()[(area.x + x, area.y + y)];
                    let mut style = palette.console(cell.fgcolor(), cell.bgcolor());
                    for (enabled, modifier) in [
                        (cell.bold(), Modifier::BOLD),
                        (cell.dim(), Modifier::DIM),
                        (cell.italic(), Modifier::ITALIC),
                        (cell.underline(), Modifier::UNDERLINED),
                        (cell.inverse(), Modifier::REVERSED),
                    ] {
                        if enabled {
                            style = style.add_modifier(modifier);
                        }
                    }
                    // Avoid displaying half a wide glyph when the PTY resize fails.
                    let symbol = if cell.has_contents() && (!cell.is_wide() || x + 1 < area.width) {
                        cell.contents()
                    } else {
                        " "
                    };
                    output.set_symbol(symbol).set_style(style);
                }
            }
        }
        let (y, x) = terminal.cursor_position();
        if focused
            && active
            && session.console.exit.is_none()
            && !terminal.hide_cursor()
            && terminal.scrollback() == 0
            && x < area.width
            && y < area.height
        {
            frame.set_cursor_position((area.x + x, area.y + y));
        }
    }
}

/// Fits a session label to its text while reserving a cell for its close button.
fn session_button_width(title: &str, list_width: u16) -> u16 {
    (display_width(title).saturating_add(2) as u16).min(list_width.saturating_sub(1))
}

/// Fits the sidebar to its widest row while reserving space for terminal output.
fn session_list_width(consoles: &Consoles, body_width: u16, language: Language) -> u16 {
    let content_width = consoles
        .sessions
        .iter()
        .enumerate()
        .map(|(index, session)| {
            let marker = if session.console.exit.is_some() {
                "○ "
            } else {
                ""
            };
            let title = format!("{marker}{} {}", session.number, session.name(language));
            display_width(&title)
                .saturating_add(3)
                .saturating_add(usize::from(consoles.is_split_session(index)))
        })
        .max()
        .unwrap_or_default();
    let content_width = u16::try_from(content_width).unwrap_or(u16::MAX);
    content_width.min(21).min(body_width.saturating_sub(1) / 2)
}
