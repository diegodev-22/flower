//! Draws the General settings form and its mouse targets.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
};

use crate::{
    app::{General, GeneralField},
    i18n::Language,
};

use super::{
    ACCENT, BAR, GeneralTarget, INK, PANE, Screen, TEXT, border_color, buttons, label, row,
    settings_dialog, style,
};

pub(super) fn draw(
    frame: &mut Frame<'_>,
    language: Language,
    general: &General,
    screen: &mut Screen,
) {
    let border = border_color(general.preferences.border_color);
    let inner = settings_dialog(frame, (64, 11), language, "settings-general", border);
    let [language_row, border_row, theme_row, actions_row] = if inner.height >= 9 {
        [1, 3, 5, 7]
    } else {
        [0, 1, 2, inner.height.saturating_sub(1)]
    };
    let heading_width = (inner.width / 2).min(24);
    for (field, line) in GeneralField::ALL
        .into_iter()
        .zip([language_row, border_row])
    {
        let area = row(inner, line);
        let value_width = match field {
            GeneralField::Language => 9,
            GeneralField::BorderColor => 12,
        };
        let [heading, previous, value, next, _] = Layout::horizontal([
            Constraint::Length(heading_width),
            Constraint::Length(3),
            Constraint::Length(
                inner
                    .width
                    .saturating_sub(heading_width + 6)
                    .min(value_width),
            ),
            Constraint::Length(3),
            Constraint::Min(0),
        ])
        .areas(area);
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
            " "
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

    let [heading, value] =
        Layout::horizontal([Constraint::Length(heading_width), Constraint::Min(0)])
            .areas(row(inner, theme_row));
    label(
        frame,
        heading,
        &language.text("settings-theme-color"),
        style(TEXT, PANE),
    );
    label(
        frame,
        value,
        &language.text("theme-terminal"),
        style(TEXT, PANE).add_modifier(Modifier::BOLD),
    );
    if inner.height >= 4 {
        let apply = language.text("button-apply");
        let cancel = language.text("button-cancel");
        buttons(
            frame,
            row(inner, actions_row),
            &apply,
            &format!("{cancel} [Esc]"),
            screen,
        );
    }
}
