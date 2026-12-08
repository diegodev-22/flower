//! Renders editable keyboard bindings and their capture and conflict feedback.
//!
//! The clipped list area is also the mouse wheel and keyboard page target.
//! Section headings occupy rows in the same list as the bindings, so they
//! participate in scrolling and page calculations.

use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier},
    widgets::{Paragraph, Wrap},
};

use crate::{
    app::{ShortcutEditor, shortcut_count, shortcut_title},
    editor::text::display_width,
    i18n::Language,
    settings::shortcuts::{SHORTCUT_ROWS, ShortcutRow, Shortcuts},
};

use super::{Axis, Screen, UiFrame, label, row, scrollbar, settings_dialog, style};

pub(super) fn draw(
    frame: &mut UiFrame<'_, '_>,
    language: Language,
    border: Color,
    editor: &mut ShortcutEditor,
    shortcuts: &Shortcuts,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let inner = settings_dialog(frame, (86, 27), language, "settings-shortcuts", border);
    let padding = u16::from(inner.height >= 9);
    let [list, notice, footer] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(padding + u16::from(inner.height >= 4)),
        Constraint::Length(u16::from(inner.height >= 2)),
    ])
    .areas(inner);
    screen.shortcut_rows = list;
    let page = usize::from(list.height);
    let last = shortcut_count().saturating_sub(page.max(1));
    editor.top = editor.top.min(last);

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
    for (index, entry) in SHORTCUT_ROWS.iter().enumerate().skip(editor.top).take(page) {
        let offset = (index - editor.top) as u16;
        match entry {
            ShortcutRow::Heading(title) => label(
                frame,
                row(bindings, offset),
                &language.text(title),
                style(border, palette.pane).add_modifier(Modifier::BOLD),
            ),
            ShortcutRow::Binding(item) => {
                let selected = editor.selected == Some(index);
                let action = format!("  {}", shortcut_title(item, language));
                let action_style = if selected {
                    palette.selected_text(palette.text)
                } else {
                    style(palette.text, palette.pane)
                };
                label(frame, row(actions, offset), &action, action_style);
                let text = if selected && editor.capturing {
                    format!(" {} ", language.text("shortcuts-listening"))
                } else {
                    let key = if item.label == "shortcut-discard" {
                        shortcuts.discard_key(language)
                    } else {
                        shortcuts.key(item).to_string()
                    };
                    format!(" {key} ")
                };
                let mut keycap = row(keys, offset);
                keycap.width = keycap.width.min(display_width(&text) as u16);
                label(
                    frame,
                    keycap,
                    &text,
                    if selected {
                        style(palette.ink, palette.accent)
                    } else {
                        style(palette.text, palette.bar)
                    },
                );
                screen
                    .shortcut_bindings
                    .push((index, row(bindings, offset)));
            }
        }
    }

    if has_scrollbar {
        screen.shortcut_scroll = scrollbar::draw(
            frame,
            track,
            Axis::Vertical,
            editor.top,
            last,
            style(border, palette.pane),
            style(palette.muted, palette.pane),
        );
    }
    let note = editor.notice.as_ref().map_or_else(
        || {
            language.text(if editor.capturing {
                "shortcuts-capture-hint"
            } else {
                "shortcuts-edit-hint"
            })
        },
        |notice| notice.render(language),
    );
    frame.render_widget(
        Paragraph::new(note.as_ref())
            .style(style(palette.text, palette.pane))
            .wrap(Wrap { trim: true }),
        notice,
    );
    draw_footer(frame, footer, language, editor, screen);
}

fn draw_footer(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    language: Language,
    editor: &ShortcutEditor,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let close = format!(
        " {} [Esc] ",
        language.text(if editor.capturing {
            "button-cancel"
        } else {
            "button-close"
        })
    );
    let reset = format!(" {} [Del] ", language.text("shortcuts-reset"));
    let close_width = area.width.min(display_width(&close) as u16);
    let reset_width = if editor.selected.is_some() && !editor.capturing {
        area.width
            .saturating_sub(close_width + 1)
            .min(display_width(&reset) as u16)
    } else {
        0
    };
    let [_, reset_button, _, button] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(reset_width),
        Constraint::Length(u16::from(reset_width > 0)),
        Constraint::Length(close_width),
    ])
    .areas(area);
    label(
        frame,
        reset_button,
        &reset,
        style(palette.text, palette.bar),
    );
    label(frame, button, &close, style(palette.ink, palette.accent));
    screen.cancel = button;
    screen.shortcut_reset = reset_button;
}
