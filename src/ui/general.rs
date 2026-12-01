//! Draws the General settings form and its mouse targets.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
};

use crate::{
    app::{General, GeneralField},
    i18n::Language,
};

use super::{
    ACCENT, BAR, GeneralTarget, INK, MUTED, PANE, Screen, TEXT, border_color, buttons, dialog,
    label, row, style,
};

pub(super) fn draw(
    frame: &mut Frame<'_>,
    language: Language,
    general: &General,
    screen: &mut Screen,
) {
    let inner = dialog(
        frame,
        frame.area(),
        (68, 9),
        &language.text("settings-general"),
    );
    let heading_width = (inner.width / 2).min(23);
    for (index, field) in GeneralField::ALL.into_iter().enumerate() {
        let area = row(inner, index as u16);
        let [heading, previous, value, next] = Layout::horizontal([
            Constraint::Length(heading_width),
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(3),
        ])
        .areas(area);
        let (title, choice, swatch) = match field {
            GeneralField::Language => (
                "settings-language",
                general.preferences.language.name_key(),
                None,
            ),
            GeneralField::BorderColor => {
                let color = general.preferences.border_color;
                (
                    "settings-border-color",
                    color.details().1,
                    Some(border_color(color)),
                )
            }
        };
        let value_style = if general.field == field {
            style(INK, ACCENT)
        } else {
            style(TEXT, BAR)
        };
        label(
            frame,
            heading,
            &format!(" {}", language.text(title)),
            style(TEXT, PANE),
        );
        label(frame, previous, " ‹ ", style(TEXT, BAR));
        label(
            frame,
            value,
            &format!("    {}", language.text(choice)),
            value_style,
        );
        if let Some(color) = swatch
            && value.width >= 3
        {
            let sample = Rect::new(value.x + 1, value.y, 2, value.height);
            label(frame, sample, "  ", style(INK, color));
        }
        label(frame, next, " › ", style(TEXT, BAR));
        screen.general_fields.push(GeneralTarget {
            field,
            area,
            previous,
            next,
        });
    }

    let [heading, value] =
        Layout::horizontal([Constraint::Length(heading_width), Constraint::Min(0)])
            .areas(row(inner, 2));
    label(
        frame,
        heading,
        &format!(" {}", language.text("settings-theme-color")),
        style(TEXT, PANE),
    );
    label(
        frame,
        value,
        &format!(" {}", language.text("theme-system")),
        style(TEXT, PANE),
    );
    label(
        frame,
        row(inner, 3),
        &language.text("theme-system-help"),
        style(MUTED, PANE),
    );
    label(
        frame,
        row(inner, 5),
        &language.text("settings-general-help"),
        style(MUTED, PANE),
    );
    buttons(
        frame,
        row(inner, 6),
        &language.text("button-apply"),
        &language.text("button-cancel"),
        screen,
    );
}
