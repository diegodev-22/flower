//! Draws the Editing settings checkboxes and records their clickable areas.
//!
//! Short terminals show the subset containing the focused option so every
//! checkbox remains reachable by keyboard.

use ratatui::{Frame, layout::Rect};

use crate::{app::Editing, editor::text::display_width, i18n::Language, settings::EditingOption};

use super::{
    ACCENT, BAR, INK, Screen, TEXT, border_color, buttons, label, row, settings_dialog, style,
};

/// Renders the draft values; only Apply changes the editor's preferences.
pub(super) fn draw(
    frame: &mut Frame<'_>,
    language: Language,
    editing: &Editing,
    screen: &mut Screen,
) {
    let border = border_color(editing.preferences.border_color);
    let inner = settings_dialog(frame, (56, 10), language, "settings-editing", border);
    if inner.is_empty() {
        return;
    }
    let padding = u16::from(usize::from(inner.height) > EditingOption::ALL.len() + 2);
    let actions_row = inner.height - 1 - padding;
    let visible = usize::from(actions_row.saturating_sub(padding));
    let first = (editing.field as usize + 1).saturating_sub(visible);
    for (index, option) in EditingOption::ALL
        .into_iter()
        .skip(first)
        .take(visible)
        .enumerate()
    {
        let title = language.text(match option {
            EditingOption::WrapLines => "settings-wrap-lines",
            EditingOption::LineNumbers => "settings-line-numbers",
            EditingOption::IndentGuides => "settings-indent-guides",
            EditingOption::AutoCloseDelimiters => "settings-auto-close-delimiters",
        });
        let mark = if editing.preferences.editing.enabled(option) {
            "[x]"
        } else {
            "[ ]"
        };
        let text = format!(" {mark} {title} ");
        let area = row(inner, padding + index as u16);
        let toggle = Rect {
            width: area.width.min(display_width(&text) as u16),
            ..area
        };
        let colors = if option == editing.field {
            style(INK, ACCENT)
        } else {
            style(TEXT, BAR)
        };
        label(frame, toggle, &text, colors);
        screen.editing_fields.push((option, toggle));
    }
    buttons(
        frame,
        row(inner, actions_row),
        &language.text("button-apply"),
        &format!("{} [Esc]", language.text("button-cancel")),
        screen,
    );
}
