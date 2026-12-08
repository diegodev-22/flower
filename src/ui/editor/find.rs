//! Renders the document search popup above the active source view.
//!
//! The popup reserves its rows so the selected match cannot sit underneath it.
//! Small views keep the query usable even when the border or buttons do not fit.

use ratatui::{
    layout::{Constraint, Layout, Position, Rect},
    style::Color,
    widgets::Block,
};

use crate::{
    app::{DocumentFind, FindAction},
    editor::text::display_width,
    i18n::{Language, Message},
    settings::shortcuts::Shortcuts,
    ui::{Screen, UiFrame, dialogs::field, label, popup, row, style},
};

/// Reserves a top-right rectangle and returns the remaining source view.
pub(super) fn reserve(area: Rect) -> (Rect, Rect) {
    let width = area.width.min(46);
    let height = match (area.height, width) {
        (0, _) => 0,
        (4, 12..) => 3,
        (5.., 12..) => 4,
        _ => 1,
    };
    let bounds = Rect::new(area.right() - width, area.y, width, height);
    let text = Rect::new(area.x, bounds.bottom(), area.width, area.height - height);
    (bounds, text)
}

pub(in crate::ui) fn draw(
    frame: &mut UiFrame<'_, '_>,
    find: &mut DocumentFind,
    language: Language,
    border: Color,
    shortcuts: &Shortcuts,
    pointer: Option<Position>,
    screen: &mut Screen,
) {
    let bounds = screen.find_popup;
    if bounds.is_empty() {
        return;
    }
    let palette = frame.palette;
    let inner = if bounds.width >= 8 && bounds.height >= 3 {
        popup(frame, bounds, &language.text("find-title"), border)
    } else {
        frame.render_widget(
            Block::default().style(style(palette.text, palette.pane)),
            bounds,
        );
        bounds
    };
    let status = if let Some(error) = &find.error {
        if inner.height > 1 {
            "".into()
        } else {
            error.render(language)
        }
    } else if find.pending() {
        language.text("search-pending")
    } else if let Some(current) = find.current {
        Message::new("find-position")
            .with("current", current + 1)
            .with("total", find.count())
            .render(language)
    } else if find.input.as_str().is_empty() {
        "".into()
    } else {
        language.text("find-no-matches")
    };
    let button_width = match inner.width {
        0..=4 => 0,
        5..=21 => 1,
        _ => 3,
    };
    let status = if status.is_empty() {
        String::new()
    } else {
        format!(" {status} ")
    };
    let status_width = (display_width(&status) as u16)
        .min(inner.width.saturating_sub(3 * button_width + 6))
        .min(20);
    let [input, count, previous, next, close] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(status_width),
        Constraint::Length(button_width),
        Constraint::Length(button_width),
        Constraint::Length(button_width),
    ])
    .areas(row(inner, 0));
    screen.find_input = input;
    field(frame, input, &find.input, &mut find.left, true);
    if find.input.as_str().is_empty() && input.width > 1 {
        label(
            frame,
            Rect::new(input.x + 1, input.y, input.width - 1, input.height),
            &language.text("find-placeholder"),
            style(palette.muted, palette.bar),
        );
    }
    let error_style = style(palette.warning, palette.pane);
    if let Some(error) = &find.error {
        if inner.height > 1 {
            label(frame, row(inner, 1), &error.render(language), error_style);
        } else {
            label(frame, count, &status, error_style);
        }
    } else {
        label(frame, count, &status, style(palette.muted, palette.pane));
        let options = row(inner, 1);
        let [case, whole, hint] = Layout::horizontal([
            Constraint::Length(options.width.min(4)),
            Constraint::Length(options.width.saturating_sub(4).min(4)),
            Constraint::Min(0),
        ])
        .areas(options);
        for (action, area, symbol, active) in [
            (FindAction::MatchCase, case, " Aa ", find.match_case),
            (FindAction::WholeWord, whole, " ab ", find.whole_word),
        ] {
            button(frame, screen, action, area, symbol, active, pointer);
        }
        if hint.width >= 18 && !hint.is_empty() {
            let keys = format!(
                "  ↑ {}  ↓ {}",
                shortcuts.display("shortcut-find-previous"),
                shortcuts.display("shortcut-find-next"),
            );
            label(frame, hint, &keys, style(palette.muted, palette.pane));
        }
    }
    for (action, area, symbol) in [
        (FindAction::Previous, previous, "↑"),
        (FindAction::Next, next, "↓"),
        (FindAction::Close, close, "×"),
    ] {
        let text = if button_width == 3 {
            format!(" {symbol} ")
        } else {
            symbol.to_owned()
        };
        button(frame, screen, action, area, &text, false, pointer);
    }
}

fn button(
    frame: &mut UiFrame<'_, '_>,
    screen: &mut Screen,
    action: FindAction,
    area: Rect,
    text: &str,
    active: bool,
    pointer: Option<Position>,
) {
    if area.is_empty() {
        return;
    }
    let palette = frame.palette;
    let colors = if pointer.is_some_and(|point| area.contains(point)) {
        style(palette.ink, palette.muted)
    } else if active {
        palette.selected_text(palette.text)
    } else {
        style(palette.text, palette.bar)
    };
    label(frame, area, text, colors);
    screen.find_buttons.push((action, area));
}
