//! Renders terminal grids and the session list inside the editor column.

use ratatui::{
    Frame,
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
};

use crate::app::{App, ConsoleAction, Focus, Overlay};

use super::{
    ACCENT, BAR, INK, MUTED, Screen, TERMINAL_STYLE, buttons_in_row, label, pane, row, style,
    workbench_border,
};

pub(super) fn draw(frame: &mut Frame<'_>, app: &mut App, screen: &mut Screen) {
    let area = screen.terminal_panel;
    if area.is_empty() {
        return;
    }
    let language = app.language();
    let focused = app.focus == Focus::Terminal && matches!(app.overlay, Overlay::None);
    let border = workbench_border(app.settings.preferences.border_color, focused);
    let title = format!(" {} ↕ ", language.text("terminal-title"));
    let block = pane(&title, border, TERMINAL_STYLE);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [header, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(inner);
    let toolbar = [
        (ConsoleAction::New, " + "),
        (ConsoleAction::Split, " ◫ "),
        (ConsoleAction::Toggle, " − "),
    ];
    buttons_in_row(frame, header, toolbar, &mut screen.console_buttons);
    if body.is_empty() {
        return;
    }
    let list_width = (body.width / 4).clamp(5, 21).min(body.width / 2);
    let [grids, list] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(list_width)]).areas(body);
    screen.console_list = list;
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
        let [select, close] =
            Layout::horizontal([Constraint::Min(0), Constraint::Length(1)]).areas(area);
        let name = if session.console.exit.is_some() {
            "○"
        } else {
            " "
        };
        let title = format!("{name}{} {}", session.number, session.name);
        let selection = if index == consoles.active {
            style(INK, ACCENT)
        } else {
            style(MUTED, BAR)
        };
        label(frame, select, &title, selection);
        label(frame, close, "×", style(MUTED, BAR));
        screen.console_buttons.extend([
            (ConsoleAction::Select(index), select),
            (ConsoleAction::Close(index), close),
        ]);
    }
    let indices: Vec<_> = consoles.visible_sessions().collect();
    let areas = if indices.len() == 2 && grids.width >= 5 {
        let [left, seam, right] = Layout::horizontal([
            Constraint::Percentage(50),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(grids);
        for height in 0..seam.height {
            label(frame, row(seam, height), "│", border);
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
        session.console.resize(area.height, area.width);
        screen.console_grids.push((index, area));
        let terminal = session.console.screen();
        for y in 0..area.height {
            for x in 0..area.width {
                if let Some(cell) = terminal.cell(y, x) {
                    let output = &mut frame.buffer_mut()[(area.x + x, area.y + y)];
                    let mut style = Style::new()
                        .fg(color(cell.fgcolor()))
                        .bg(color(cell.bgcolor()));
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

fn color(color: vt100::Color) -> Color {
    match color {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(index) => Color::Indexed(index),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}
