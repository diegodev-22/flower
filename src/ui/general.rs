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
    ACCENT, BAR, GeneralTarget, INK, MUTED, PANE, Screen, TEXT, border_color, buttons, label, row,
    settings_dialog, style,
};

pub(super) fn draw(
    frame: &mut Frame<'_>,
    language: Language,
    general: &General,
    screen: &mut Screen,
) {
    let border = border_color(general.preferences.border_color);
    let inner = settings_dialog(frame, (68, 13), language, "settings-general", border);
    let [
        language_row,
        border_row,
        theme_row,
        theme_help_row,
        hint_row,
        actions_row,
    ] = if inner.height >= 11 {
        [1, 3, 5, 6, 8, 9]
    } else {
        [0, 1, 2, 3, 4, 5]
    };
    let heading_width = (inner.width / 2).min(24);
    for (field, line) in GeneralField::ALL
        .into_iter()
        .zip([language_row, border_row])
    {
        let area = row(inner, line);
        let [heading, previous, value, next, _] = Layout::horizontal([
            Constraint::Length(heading_width),
            Constraint::Length(3),
            Constraint::Length(inner.width.saturating_sub(heading_width + 6).min(22)),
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
        &language.text("theme-system"),
        style(TEXT, PANE).add_modifier(Modifier::BOLD),
    );
    label(
        frame,
        row(inner, theme_help_row),
        &language.text("theme-system-help"),
        style(MUTED, PANE),
    );
    label(
        frame,
        row(inner, hint_row),
        &language.text("settings-general-help"),
        style(MUTED, PANE),
    );
    if inner.height >= 4 {
        // In short panes keep the controls visible and let the last row
        // replace the explanatory text.
        let actions = row(inner, actions_row.min(inner.height - 1));
        let apply = language.text("button-apply");
        let cancel = language.text("button-cancel");
        if inner.width >= 38 {
            buttons(
                frame,
                actions,
                &format!("{apply} [Enter]"),
                &format!("{cancel} [Esc]"),
                screen,
            );
        } else {
            buttons(frame, actions, &apply, &cancel, screen);
        }
    }
}
