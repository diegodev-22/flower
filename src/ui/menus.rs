//! Renders the menu bar and its dropdowns.
//!
//! Hit targets are recorded from actual terminal cells after localization
//! and clipping. Keyboard navigation remains available in narrow terminals
//! where the complete menu bar cannot fit.
//! Labels and shortcut text share a row, but the application's menu state
//! supplies the selected item independently of what fits on screen.

use std::borrow::Cow;

use ratatui::{
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    widgets::Block,
};

use crate::{
    app::{Command, ExplorerAction, ExplorerTarget, Menu, MenuItem, Overlay, file_name},
    editor::text::{clip_line, display_width},
    i18n::Language,
    settings::shortcuts::Shortcuts,
};

use super::{Screen, UiFrame, label, palette::Palette, popup, row, style};

pub(super) fn bar(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    language: Language,
    overlay: &Overlay,
    border: Color,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    screen.topbar = area;
    let content = if area.height >= 3 {
        let block = Block::bordered()
            .border_style(Style::new().fg(border))
            .style(palette.canvas());
        let content = block.inner(area);
        frame.render_widget(block, area);
        content
    } else {
        frame.render_widget(Block::default().style(palette.canvas()), area);
        area
    };
    let mut x = content.x;
    for menu in Menu::ALL {
        let title = format!(" {} ", language.text(menu.label()));
        let width = (display_width(&title) as u16).min(content.right().saturating_sub(x));
        let target = Rect::new(x, content.y, width, content.height);
        let active = matches!(overlay, Overlay::Menu { menu: active, .. } if menu == *active);
        let button_style = if active {
            palette.selected_text()
        } else {
            palette.canvas()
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
    if width <= content.right().saturating_sub(x) {
        let branding = Rect::new(content.right() - width, content.y, width, content.height);
        label(frame, branding, &brand, palette.canvas().fg(palette.muted));
    }
}

pub(super) fn dropdown(
    frame: &mut UiFrame<'_, '_>,
    menu: Menu,
    selected: usize,
    language: Language,
    border: Color,
    shortcuts: &Shortcuts,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let bounds = frame.area();
    let items = menu.items();
    let width = bounds.width.min(match menu {
        Menu::File => 42,
        Menu::Settings => 34,
        Menu::Terminal => 50,
        Menu::Run => 42,
        Menu::Git => 58,
    });
    let x = screen
        .menu_buttons
        .iter()
        .find(|(item, _)| *item == menu)
        .map_or(bounds.x, |(_, rect)| rect.x)
        .min(bounds.right().saturating_sub(width));
    let y = screen.topbar.bottom().min(bounds.bottom());
    let area = Rect::new(
        x,
        y,
        width,
        bounds
            .bottom()
            .saturating_sub(y)
            .min(items.len() as u16 + 2),
    );
    let inner = popup(frame, area, &language.text(menu.label()), border);
    let height = usize::from(inner.height);
    let start = (selected + 1).saturating_sub(height);
    for (index, &item) in items.iter().enumerate().skip(start).take(height) {
        let target = row(inner, (index - start) as u16);
        let title = item.label();
        let shortcut = shortcuts.display(title);
        let suffix = if matches!(
            item,
            MenuItem::File(Command::OpenFile | Command::OpenFolder)
        ) {
            "..."
        } else {
            ""
        };
        let title = format!(" {}{suffix}", language.text(title));
        let text = columns(&title, &shortcut, target.width, 20);
        label(
            frame,
            target,
            &text,
            option_style(palette, selected == index),
        );
        screen.menu_rows.push((item, target));
    }
}

/// Draws the Explorer popup beside the pointer, clamped to the terminal edges.
pub(super) fn explorer_menu(
    frame: &mut UiFrame<'_, '_>,
    target: &ExplorerTarget,
    anchor: Position,
    selected: usize,
    language: Language,
    border: Color,
    screen: &mut Screen,
) {
    let items: Vec<_> = ExplorerAction::items(target.directory)
        .iter()
        .map(|action| language.text(action.label()))
        .collect();
    context_menu(
        frame,
        &file_name(&target.path),
        &items,
        anchor,
        selected,
        border,
        &mut screen.explorer_actions,
    );
}

/// Draws a pointer menu on the side with room, keeping all hit targets in bounds.
pub(super) fn context_menu(
    frame: &mut UiFrame<'_, '_>,
    name: &str,
    items: &[Cow<'_, str>],
    anchor: Position,
    selected: usize,
    border: Color,
    targets: &mut Vec<(usize, Rect)>,
) {
    let palette = frame.palette;
    let width = items
        .iter()
        .map(|item| display_width(item) + 4)
        .max()
        .unwrap_or_default()
        .max(display_width(name).min(30) + 4);
    let bounds = frame.area();
    let width = (width as u16).min(bounds.width);
    let height = (items.len() as u16 + 2).min(bounds.height);
    let x = if bounds.right().saturating_sub(anchor.x) >= width {
        anchor.x
    } else {
        anchor.x.saturating_add(1).saturating_sub(width)
    };
    let y = if bounds.bottom().saturating_sub(anchor.y.saturating_add(1)) >= height {
        anchor.y.saturating_add(1)
    } else {
        anchor.y.saturating_sub(height)
    };
    let area = Rect::new(
        x.clamp(bounds.x, bounds.right() - width),
        y.clamp(bounds.y, bounds.bottom() - height),
        width,
        height,
    );
    let title = clip_line(name, 0, usize::from(width.saturating_sub(4)));
    let inner = popup(frame, area, &title, border);
    let start = (selected + 1).saturating_sub(usize::from(inner.height));
    for (index, item) in items
        .iter()
        .enumerate()
        .skip(start)
        .take(usize::from(inner.height))
    {
        let rect = row(inner, (index - start) as u16);
        let title = format!(" {item}");
        label(
            frame,
            rect,
            &title,
            option_style(palette, selected == index),
        );
        targets.push((index, rect));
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

fn option_style(palette: &Palette, selected: bool) -> Style {
    if selected {
        palette.selected_text()
    } else {
        style(palette.text, palette.pane)
    }
}
