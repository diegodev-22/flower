//! Renders the keyboard reference with section headings and a scroll position.
//!
//! The clipped list area is also the mouse wheel and keyboard page target.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier},
    widgets::{Scrollbar, ScrollbarOrientation, ScrollbarState},
};

use crate::{
    app::{ShortcutRow, shortcut_count, shortcuts},
    editor::text::display_width,
    i18n::Language,
};

use super::{ACCENT, BAR, INK, MUTED, PANE, Screen, TEXT, label, row, settings_dialog, style};

pub(super) fn draw(
    frame: &mut Frame<'_>,
    language: Language,
    border: Color,
    top: &mut usize,
    screen: &mut Screen,
) {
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
                style(border, PANE).add_modifier(Modifier::BOLD),
            ),
            ShortcutRow::Binding { action, keys: text } => {
                let action = format!("  {}", language.text(action));
                label(frame, row(actions, index), &action, style(TEXT, PANE));
                let text = format!(" {text} ");
                let mut keycap = row(keys, index);
                keycap.width = keycap.width.min(display_width(&text) as u16);
                label(frame, keycap, &text, style(TEXT, BAR));
            }
        }
    }

    if has_scrollbar {
        let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .thumb_style(style(border, PANE))
            .track_style(style(MUTED, PANE));
        let mut state = ScrollbarState::new(last + 1)
            .position(*top)
            .viewport_content_length(page);
        frame.render_stateful_widget(bar, track, &mut state);
    }
    draw_footer(frame, footer, language, screen);
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, language: Language, screen: &mut Screen) {
    let close = format!(" {} [Esc] ", language.text("button-close"));
    let [hint, _, button] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(display_width(&close) as u16),
    ])
    .areas(area);
    label(
        frame,
        hint,
        &language.text("settings-shortcuts-help"),
        style(MUTED, PANE),
    );
    label(frame, button, &close, style(INK, ACCENT));
    screen.cancel = button;
}
