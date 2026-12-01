//! Renders the menu bar and its dropdowns.
//!
//! Hit targets are recorded from actual terminal cells after localization
//! and clipping. Keyboard navigation remains available in narrow terminals
//! where the complete menu bar cannot fit.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::Block,
};

use crate::{
    app::{Command, Menu, MenuItem, Overlay},
    editor::text::{clip_line, display_width},
    i18n::Language,
};

use super::{
    ACCENT, INK, MUTED, PANE, Screen, TERMINAL_STYLE, TEXT, label, popup, popup_content, row, style,
};

pub(super) fn bar(
    frame: &mut Frame<'_>,
    area: Rect,
    language: Language,
    overlay: &Overlay,
    screen: &mut Screen,
) {
    frame.render_widget(Block::default().style(TERMINAL_STYLE), area);
    let mut x = area.x;
    for menu in Menu::ALL {
        let title = format!(" {} ", language.text(menu.label()));
        let width = (display_width(&title) as u16).min(area.right().saturating_sub(x));
        let target = Rect::new(x, area.y, width, area.height);
        let active = matches!(overlay, Overlay::Menu { menu: active, .. } if menu == *active);
        let button_style = if active {
            style(INK, ACCENT)
        } else {
            TERMINAL_STYLE
        };
        label(
            frame,
            target,
            &title,
            button_style.add_modifier(Modifier::BOLD),
        );
        screen.menu_buttons.push((menu, target));
        x += width;
    }
    let brand = language.text("brand");
    let width = display_width(&brand) as u16 + 1;
    if width <= area.right().saturating_sub(x) {
        let branding = Rect::new(area.right() - width, area.y, width, area.height);
        label(
            frame,
            branding,
            &brand,
            TERMINAL_STYLE.add_modifier(Modifier::DIM),
        );
    }
}

pub(super) fn dropdown(
    frame: &mut Frame<'_>,
    menu: Menu,
    selected: usize,
    language: Language,
    border: Color,
    screen: &mut Screen,
) {
    let bounds = frame.area();
    let items = menu.items();
    let width = bounds.width.min(42);
    let height = if menu == Menu::File {
        items.len() as u16 + 2
    } else {
        9
    };
    let x = screen
        .menu_buttons
        .iter()
        .find(|(item, _)| *item == menu)
        .map_or(bounds.x, |(_, rect)| rect.x)
        .min(bounds.right().saturating_sub(width));
    let area = Rect::new(
        x,
        bounds.y.saturating_add(1),
        width,
        bounds.height.saturating_sub(1).min(height),
    );
    let inner = popup(frame, area, &language.text(menu.label()), border);
    let detailed = menu == Menu::Settings && inner.height >= 6 && inner.width >= 32;
    let (inner, height, stride, offset) = if detailed {
        (popup_content(inner), items.len(), 3, 1)
    } else {
        (inner, usize::from(inner.height), 1, 0)
    };
    let start = (selected + 1).saturating_sub(height);
    for (index, &item) in items.iter().enumerate().skip(start).take(height) {
        let line = ((index - start) * stride + offset) as u16;
        let mut target = row(inner, line);
        let (title, shortcut) = item.details();
        let suffix = if matches!(
            item,
            MenuItem::File(Command::OpenFile | Command::OpenFolder)
        ) {
            "..."
        } else {
            ""
        };
        let title = format!(" {}{suffix}", language.text(title));
        let text = columns(&title, shortcut, target.width, 16);
        label(frame, target, &text, option_style(selected == index));
        if detailed {
            let detail = if item == MenuItem::General {
                "settings-general-description"
            } else {
                "settings-shortcuts-description"
            };
            label(
                frame,
                row(inner, line + 1),
                &format!(" {}", language.text(detail)),
                style(MUTED, PANE),
            );
            target.height += 1;
        }
        screen.menu_rows.push((item, target));
    }
}

/// Keeps the key combination visible when the translated label is long.
fn columns(title: &str, keys: &str, width: u16, desired_keys: usize) -> String {
    let width = usize::from(width);
    if keys.is_empty() || width < 16 {
        return clip_line(title, 0, width);
    }
    let keys_width = desired_keys.min(width / 2);
    let title_width = width - keys_width - 1;
    let text = clip_line(title, 0, title_width);
    let gap = title_width + 1 - display_width(&text);
    format!("{text}{:gap$}{}", "", clip_line(keys, 0, keys_width))
}

fn option_style(selected: bool) -> Style {
    if selected {
        style(INK, ACCENT)
    } else {
        style(TEXT, PANE)
    }
}
