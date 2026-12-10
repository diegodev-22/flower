//! Draws the General settings form and its mouse targets.
//!
//! Selectors display draft preferences in the shared settings layout.

#[cfg(windows)]
use ratatui::style::Style;
use ratatui::{layout::Rect, style::Modifier};

use crate::{
    app::{General, GeneralField},
    i18n::Language,
};

use super::{
    GeneralTarget, Screen, UiFrame, buttons, dialogs::settings_selector, label, row,
    settings_dialog, style,
};

pub(super) fn draw(
    frame: &mut UiFrame<'_, '_>,
    language: Language,
    general: &General,
    cancel_key: &str,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let border = palette.border(general.preferences.border_color);
    let fields = general.fields();
    let height = 13.max(fields.len() as u16 + 5);
    let inner = settings_dialog(frame, (72, height), language, "settings-general", border);
    if inner.is_empty() {
        return;
    }
    let padding = u16::from(usize::from(inner.height) >= fields.len() + 3);
    let actions_row = inner.height.saturating_sub(1);
    let visible = usize::from(actions_row.saturating_sub(padding));
    let first = (general.field as usize + 1).saturating_sub(visible);
    for (index, field) in fields.iter().copied().skip(first).take(visible).enumerate() {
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
            GeneralField::Theme => (
                "settings-theme",
                general.preferences.theme.details().1,
                None,
            ),
            GeneralField::HideExplorer => (
                "settings-hide-explorer",
                toggle_label(general.preferences.hide_explorer),
                None,
            ),
            GeneralField::AutoHideMenu => (
                "settings-auto-hide-menu",
                toggle_label(general.preferences.auto_hide_menu),
                None,
            ),
            #[cfg(windows)]
            GeneralField::DiscordPresence => (
                "settings-discord-presence",
                toggle_label(general.preferences.discord_presence),
                None,
            ),
            #[cfg(windows)]
            GeneralField::DiscordFileName => (
                "settings-discord-file-name",
                toggle_label(general.preferences.discord_file_name),
                None,
            ),
            #[cfg(windows)]
            GeneralField::TerminalTransparency => ("settings-terminal-transparency", "", None),
        };
        let focused = general.field == field;
        let heading_style = if focused {
            palette.selected_text().add_modifier(Modifier::BOLD)
        } else {
            style(palette.text, palette.pane)
        };
        let arrow_style = if focused {
            palette.selected_text().add_modifier(Modifier::BOLD)
        } else {
            style(palette.text, palette.bar)
        };
        let value_style = if focused {
            palette.selected_text().add_modifier(Modifier::BOLD)
        } else {
            style(palette.text, palette.bar)
        };
        label(frame, heading, &language.text(title), heading_style);
        label(frame, previous, " ‹ ", arrow_style);
        let show_swatch = value.width >= 9;
        let inset = if swatch.is_some() && show_swatch {
            "    "
        } else {
            "  "
        };
        #[cfg(windows)]
        let slider = if field == GeneralField::TerminalTransparency
            && let Some(draft) = general.transparency
        {
            draw_slider(frame, value, draft.current, value_style)
        } else {
            Rect::ZERO
        };
        if !choice.is_empty() {
            label(
                frame,
                value,
                &format!("{inset}{}", language.text(choice)),
                value_style,
            );
        }
        if let Some(color) = swatch
            && show_swatch
        {
            let sample = Rect::new(value.x + 1, value.y, 2, value.height);
            label(frame, sample, "  ", style(palette.ink, color));
        }
        label(frame, next, " › ", arrow_style);
        screen.general_fields.push(GeneralTarget {
            field,
            area,
            previous,
            next,
            #[cfg(windows)]
            slider,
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

/// Shows the percentage and returns the clickable part of the horizontal slider.
#[cfg(windows)]
fn draw_slider(frame: &mut UiFrame<'_, '_>, area: Rect, percent: u8, style: Style) -> Rect {
    let track = Rect::new(area.x, area.y, area.width.saturating_sub(5), area.height);
    if track.width >= 2 {
        let end = u32::from(track.width - 1);
        let thumb = ((u32::from(percent) * end + 50) / 100) as usize;
        let remaining = end as usize - thumb;
        let bar = format!("{}●{}", "━".repeat(thumb), "─".repeat(remaining));
        label(frame, track, &bar, style);
    }
    let value = Rect::new(track.right(), area.y, area.width - track.width, area.height);
    label(frame, value, &format!("{percent:>4}%"), style);
    if track.width >= 2 { track } else { Rect::ZERO }
}

fn toggle_label(enabled: bool) -> &'static str {
    if enabled {
        "settings-enabled"
    } else {
        "settings-disabled"
    }
}
