//! Draws the Editing settings selectors and records their clickable areas.
//!
//! Short terminals show the subset containing the focused option so every
//! selector remains reachable by keyboard.
//! The displayed values come from the draft, while the editor uses the
//! applied settings until the user confirms the dialog.

use ratatui::style::Modifier;

use crate::{app::Editing, i18n::Language, settings::EditingOption};

use super::{
    EditingTarget, Screen, UiFrame, buttons, dialogs::settings_selector, label, row,
    settings_dialog, style,
};

/// Renders the draft values; only Apply changes the editor's preferences.
pub(super) fn draw(
    frame: &mut UiFrame<'_, '_>,
    language: Language,
    editing: &Editing,
    cancel_key: &str,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let border = palette.border(editing.preferences.border_color);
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
        let [heading, previous, value, next] = settings_selector(area);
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
                palette.selected_text().add_modifier(Modifier::BOLD)
            } else {
                style(palette.text, palette.pane)
            },
        );
        let arrow_style = if focused {
            palette.selected_text().add_modifier(Modifier::BOLD)
        } else {
            style(palette.text, palette.bar)
        };
        label(frame, previous, " ‹ ", arrow_style);
        let state = format!("  {}  ", language.text(value_key));
        let state_style = if focused {
            palette.selected_text().add_modifier(Modifier::BOLD)
        } else {
            style(palette.text, palette.bar)
        };
        label(frame, value, &state, state_style);
        label(frame, next, " › ", arrow_style);
        screen.editing_fields.push(EditingTarget {
            option,
            area: heading,
            previous,
            value,
            next,
        });
    }
    buttons(
        frame,
        row(inner, actions_row),
        &language.text("button-apply"),
        &format!("{} [{cancel_key}]", language.text("button-cancel")),
        border,
        screen,
    );
}
