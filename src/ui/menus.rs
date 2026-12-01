//! Renders the menu bar, dropdowns, and settings dialogs.
//!
//! Hit targets are recorded from actual terminal cells after localization
//! and clipping. Keyboard navigation remains available in narrow terminals
//! where the complete menu bar cannot fit.

use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    widgets::{Block, Clear},
};

use crate::{
    app::{Command, Menu, MenuItem, Overlay, shortcut_count, shortcuts},
    editor::text::{clip_line, display_width},
    i18n::{Language, Message},
};

use super::{
    ACCENT, BACKGROUND, BAR, MUTED, PANE, Screen, TEXT, buttons, dialog, label, pane, row, style,
};

pub(super) fn bar(
    frame: &mut Frame<'_>,
    area: Rect,
    language: Language,
    overlay: &Overlay,
    screen: &mut Screen,
) {
    frame.render_widget(Block::default().style(style(TEXT, BAR)), area);
    let mut x = area.x;
    for menu in Menu::ALL {
        let title = format!(" {} ", language.text(menu.label()));
        let width = (display_width(&title) as u16).min(area.right().saturating_sub(x));
        let target = Rect::new(x, area.y, width, area.height);
        let active = matches!(overlay, Overlay::Menu { menu: active, .. } if menu == *active);
        let button_style = if active {
            style(BACKGROUND, ACCENT)
        } else {
            style(TEXT, BAR)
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
        label(frame, branding, &brand, style(MUTED, BAR));
    }
}

pub(super) fn dropdown(
    frame: &mut Frame<'_>,
    menu: Menu,
    selected: usize,
    language: Language,
    screen: &mut Screen,
) {
    let bounds = frame.area();
    let items = menu.items();
    let width = bounds.width.min(if menu == Menu::File { 42 } else { 28 });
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
        bounds.height.saturating_sub(1).min(items.len() as u16 + 2),
    );
    frame.render_widget(Clear, area);
    let title = format!(" {} ", language.text(menu.label()));
    let block = pane(&title, true, PANE);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let height = usize::from(inner.height);
    let start = (selected + 1).saturating_sub(height);
    for (index, &item) in items.iter().enumerate().skip(start).take(height) {
        let target = row(inner, (index - start) as u16);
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
        screen.menu_rows.push((item, target));
    }
}

pub(super) fn general(
    frame: &mut Frame<'_>,
    language: Language,
    selected: Language,
    screen: &mut Screen,
) {
    let inner = dialog(
        frame,
        frame.area(),
        (58, 8),
        &language.text("settings-general"),
    );
    label(
        frame,
        row(inner, 0),
        &language.text("settings-language"),
        style(TEXT, PANE),
    );
    for (index, option) in Language::ALL.into_iter().enumerate() {
        let area = row(inner, index as u16 + 1);
        let current = if option == language { "*" } else { " " };
        label(
            frame,
            area,
            &format!(" {current} {}", language.text(option.name_key())),
            option_style(option == selected),
        );
        screen.language_rows.push((option, area));
    }
    label(
        frame,
        row(inner, 3),
        &language.text("settings-language-help"),
        style(MUTED, PANE),
    );
    buttons(
        frame,
        row(inner, 4),
        &language.text("button-apply"),
        &language.text("button-cancel"),
        screen,
    );
}

pub(super) fn shortcut_list(
    frame: &mut Frame<'_>,
    language: Language,
    top: &mut usize,
    screen: &mut Screen,
) {
    let inner = dialog(
        frame,
        frame.area(),
        (86, 27),
        &language.text("settings-shortcuts"),
    );
    let reserved = if inner.height >= 5 { 4 } else { 0 };
    let heading = u16::from(reserved > 0) * 2;
    let area = Rect::new(
        inner.x,
        inner.y + heading,
        inner.width,
        inner.height.saturating_sub(reserved),
    );
    screen.shortcut_rows = area;
    let page = usize::from(area.height);
    let total = shortcut_count();
    *top = (*top).min(total.saturating_sub(page.max(1)));
    if reserved > 0 {
        label(
            frame,
            row(inner, 0),
            &language.text("settings-shortcuts-help"),
            style(MUTED, PANE),
        );
        let header = columns(
            &language.text("settings-action-column"),
            &language.text("settings-keys-column"),
            inner.width,
            23,
        );
        label(frame, row(inner, 1), &header, style(ACCENT, BAR));
    }
    for (index, (action, keys)) in shortcuts(language).skip(*top).take(page).enumerate() {
        let text = columns(&language.text(action), keys, area.width, 23);
        let background = if index.is_multiple_of(2) { PANE } else { BAR };
        label(
            frame,
            row(area, index as u16),
            &text,
            style(TEXT, background),
        );
    }
    if reserved > 0 {
        let position = Message::new("settings-shortcuts-position")
            .with("first", *top + 1)
            .with("last", (*top + page).min(total))
            .with("total", total)
            .render(language);
        label(
            frame,
            row(inner, inner.height - 2),
            &position,
            style(MUTED, PANE),
        );
        let close = format!(" {} [Esc] ", language.text("button-close"));
        let mut target = row(inner, inner.height - 1);
        target.width = target.width.min(display_width(&close) as u16);
        label(frame, target, &close, style(BACKGROUND, ACCENT));
        screen.cancel = target;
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

fn option_style(selected: bool) -> ratatui::style::Style {
    if selected {
        style(BACKGROUND, ACCENT)
    } else {
        style(TEXT, PANE)
    }
}
