//! Draws the Editing settings selectors and records their clickable areas.
//!
//! Short terminals show the subset containing the focused option so every
//! selector remains reachable by keyboard.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
};

use crate::{app::Editing, editor::text::display_width, i18n::Language, settings::EditingOption};

use super::{
    ACCENT, BAR, EditingTarget, INK, Screen, TEXT, border_color, buttons, label, row,
    settings_dialog, style,
};

/// Renders the draft values; only Apply changes the editor's preferences.
pub(super) fn draw(
    frame: &mut Frame<'_>,
    language: Language,
    editing: &Editing,
    screen: &mut Screen,
) {
    let border = border_color(editing.preferences.border_color);
    let inner = settings_dialog(frame, (72, 11), language, "settings-editing", border);
    if inner.is_empty() {
        return;
    }
    let padding = u16::from(usize::from(inner.height) >= EditingOption::ALL.len() + 2);
    let actions_row = inner.height.saturating_sub(1);
    let visible = usize::from(actions_row.saturating_sub(padding));
    let first = (editing.field as usize + 1).saturating_sub(visible);
    for (index, option) in EditingOption::ALL
        .into_iter()
        .skip(first)
        .take(visible)
        .enumerate()
    {
        let enabled = editing.preferences.editing.enabled(option);
        let value_key = if enabled {
            "settings-enabled"
        } else {
            "settings-disabled"
        };
        let area = row(inner, padding + index as u16);
        let [heading, previous, value, next] = Layout::horizontal([
            Constraint::Min(0),
            Constraint::Length(3),
            Constraint::Length(16),
            Constraint::Length(3),
        ])
        .areas(area);
        let focused = option == editing.field;
        label(
            frame,
            heading,
            &language.text(match option {
                EditingOption::WrapLines => "settings-wrap-lines",
                EditingOption::LineNumbers => "settings-line-numbers",
                EditingOption::IndentGuides => "settings-indent-guides",
                EditingOption::AutoCloseDelimiters => "settings-auto-close-delimiters",
            }),
            if focused {
                style(border, BAR).add_modifier(Modifier::BOLD)
            } else {
                style(TEXT, BAR)
            },
        );
        let arrow_style = if focused {
            style(INK, ACCENT)
        } else {
            style(TEXT, BAR)
        };
        label(frame, previous, " ‹ ", arrow_style);
        let state = format!(" {} ", language.text(value_key));
        let state_style = if focused {
            style(INK, ACCENT).add_modifier(Modifier::BOLD)
        } else {
            style(TEXT, BAR).add_modifier(Modifier::BOLD)
        };
        let state_area = Rect {
            width: value.width.min(display_width(&state) as u16),
            x: value.x + value.width.saturating_sub(display_width(&state) as u16) / 2,
            ..value
        };
        label(frame, state_area, &state, state_style);
        label(frame, next, " › ", arrow_style);
        screen.editing_fields.push(EditingTarget {
            option,
            area: heading,
            previous,
            value: state_area,
            next,
        });
    }
    buttons(
        frame,
        row(inner, actions_row),
        &language.text("button-apply"),
        &format!("{} [Esc]", language.text("button-cancel")),
        screen,
    );
}
