//! Renders the keyboard reference with section headings and a scroll position.
//!
//! The clipped list area is also the mouse wheel and keyboard page target.
//! Section headings occupy rows in the same list as the bindings, so they
//! participate in scrolling and page calculations.

use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier},
};

use crate::{
    app::{ShortcutRow, shortcut_count, shortcuts},
    editor::text::display_width,
    i18n::Language,
};

use super::{Axis, Screen, UiFrame, label, row, scrollbar, settings_dialog, style};

pub(super) fn draw(
    frame: &mut UiFrame<'_, '_>,
    language: Language,
    border: Color,
    top: &mut usize,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let inner = settings_dialog(frame, (86, 27), language, "settings-shortcuts", border);
    let padding = u16::from(inner.height >= 9);
    let [_, list, _, footer] = Layout::vertical([
        Constraint::Length(padding),
        Constraint::Min(0),
        Constraint::Length(padding),
        Constraint::Length(u16::from(inner.height >= 2)),
    ])
    .areas(inner);
    screen.shortcut_rows = list;
    let page = usize::from(list.height);
    let last = shortcut_count().saturating_sub(page.max(1));
    *top = (*top).min(last);

    let has_scrollbar = last > 0 && list.height >= 2 && list.width >= 24;
    let [bindings, track] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(u16::from(has_scrollbar)),
    ])
    .areas(list);
    let key_width = 23.min(bindings.width / 2);
    let gap = u16::from(bindings.width >= 28) * 2;
    let [actions, _, keys] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(gap),
        Constraint::Length(key_width),
    ])
    .areas(bindings);
    for (index, entry) in shortcuts(language).skip(*top).take(page).enumerate() {
        let index = index as u16;
        match entry {
            ShortcutRow::Heading(title) => label(
                frame,
                row(bindings, index),
                &language.text(title),
                style(border, palette.pane).add_modifier(Modifier::BOLD),
            ),
            ShortcutRow::Binding { action, keys: text } => {
                let action = format!("  {}", language.text(action));
                label(
                    frame,
                    row(actions, index),
                    &action,
                    style(palette.text, palette.pane),
                );
                let text = format!(" {text} ");
                let mut keycap = row(keys, index);
                keycap.width = keycap.width.min(display_width(&text) as u16);
                label(frame, keycap, &text, style(palette.text, palette.bar));
            }
        }
    }

    if has_scrollbar {
        screen.shortcut_scroll = scrollbar::draw(
            frame,
            track,
            Axis::Vertical,
            *top,
            last,
            style(border, palette.pane),
            style(palette.muted, palette.pane),
        );
    }
    draw_footer(frame, footer, language, screen);
}

fn draw_footer(frame: &mut UiFrame<'_, '_>, area: Rect, language: Language, screen: &mut Screen) {
    let palette = frame.palette;
    let close = format!(" {} [Esc] ", language.text("button-close"));
    let [_, button] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(area.width.min(display_width(&close) as u16)),
    ])
    .areas(area);
    label(frame, button, &close, style(palette.ink, palette.accent));
    screen.cancel = button;
}
