//! Draws the General settings form and its mouse targets.
//!
//! Selectors display draft preferences in the shared settings layout. The
//! theme row is read-only; only editable rows are recorded as field targets.

use ratatui::{Frame, layout::Rect, style::Modifier};

use crate::{
    app::{General, GeneralField},
    i18n::Language,
};

use super::{
    ACCENT, BAR, GeneralTarget, INK, PANE, Screen, TEXT, border_color, buttons,
    dialogs::settings_selector, label, row, settings_dialog, style,
};

pub(super) fn draw(
    frame: &mut Frame<'_>,
    language: Language,
    general: &General,
    screen: &mut Screen,
) {
    let border = border_color(general.preferences.border_color);
    let inner = settings_dialog(frame, (72, 11), language, "settings-general", border);
    if inner.is_empty() {
        return;
    }
    let padding = u16::from(usize::from(inner.height) >= GeneralField::ALL.len() + 3);
    let actions_row = inner.height.saturating_sub(1);
    let visible = usize::from(actions_row.saturating_sub(padding));
    let first = (general.field as usize + 1).saturating_sub(visible);
    for (index, field) in GeneralField::ALL
        .into_iter()
        .skip(first)
        .take(visible)
        .enumerate()
    {
        let area = row(inner, padding + index as u16);
        let [heading, previous, value, next] = settings_selector(area);
        let (title, choice, swatch) = match field {
            GeneralField::Language => (
                "settings-language",
                general.preferences.language.name_key(),
                None,
            ),
            GeneralField::BorderColor => (
                "settings-border-color",
                general.preferences.border_color.details().1,
                Some(border),
            ),
            GeneralField::ExplorerSide => (
                "settings-explorer-side",
                general.preferences.explorer_side.details().1,
                None,
            ),
        };
        let focused = general.field == field;
        let heading_style = if focused {
            style(border, PANE).add_modifier(Modifier::BOLD)
        } else {
            style(TEXT, PANE)
        };
        let arrow_style = if focused {
            style(INK, ACCENT)
        } else {
            style(TEXT, BAR)
        };
        let value_style = if focused {
            style(TEXT, BAR).add_modifier(Modifier::BOLD)
        } else {
            style(TEXT, BAR)
        };
        label(frame, heading, &language.text(title), heading_style);
        label(frame, previous, " ‹ ", arrow_style);
        let show_swatch = value.width >= 9;
        let inset = if swatch.is_some() && show_swatch {
            "    "
        } else {
            "  "
        };
        label(
            frame,
            value,
            &format!("{inset}{}", language.text(choice)),
            value_style,
        );
        if let Some(color) = swatch
            && show_swatch
        {
            let sample = Rect::new(value.x + 1, value.y, 2, value.height);
            label(frame, sample, "  ", style(INK, color));
        }
        label(frame, next, " › ", arrow_style);
        screen.general_fields.push(GeneralTarget {
            field,
            area,
            previous,
            next,
        });
    }

    let theme_row = padding + GeneralField::ALL.len() as u16;
    if theme_row < actions_row {
        let [heading, _, value, _] = settings_selector(row(inner, theme_row));
        label(
            frame,
            heading,
            &language.text("settings-theme-color"),
            style(TEXT, PANE),
        );
        label(
            frame,
            value,
            &format!("  {}", language.text("theme-terminal")),
            style(TEXT, PANE).add_modifier(Modifier::BOLD),
        );
    }
    buttons(
        frame,
        row(inner, actions_row),
        &language.text("button-apply"),
        &format!("{} [Esc]", language.text("button-cancel")),
        screen,
    );
}
