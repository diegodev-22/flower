//! Renders the tab strip and records its mouse targets in terminal cells.
//!
//! The visible strip is fitted around the active tab. A close target exists
//! only when its button is drawn; the reserved title width stays stable on hover.

use ratatui::{layout::Rect, style::Modifier};

use crate::{
    app::{App, file_name},
    editor::text::display_width,
};

use crate::ui::{Screen, TabTarget, UiFrame, label, style};

const CLOSE_WIDTH: u16 = 3;
pub(super) const MIN_TAB_WIDTH: u16 = 6;

pub(super) fn draw(frame: &mut UiFrame<'_, '_>, app: &App, area: Rect, screen: &mut Screen) {
    let palette = frame.palette;
    let Some(active) = app
        .active_tab_index()
        .filter(|_| area.width > 0 && area.height > 0)
    else {
        return;
    };
    let labels: Vec<_> = app
        .tabs
        .iter()
        .map(|tab| {
            let conflict = tab.text().is_some_and(|tab| tab.document.disk_conflict);
            let marker = match (conflict, tab.is_dirty()) {
                (true, true) => "!*",
                (true, false) => "! ",
                (false, true) => "* ",
                (false, false) => "  ",
            };
            format!("{marker}{}", file_name(tab.path()))
        })
        .collect();
    let widths: Vec<_> = labels
        .iter()
        .map(|text| {
            (display_width(text) + usize::from(CLOSE_WIDTH))
                .clamp(usize::from(MIN_TAB_WIDTH), 26)
                .min(usize::from(area.width)) as u16
        })
        .collect();

    // Fit earlier tabs and their separators without ever hiding the active tab.
    let mut start = active;
    let mut used = widths[active];
    while start > 0 && widths[start - 1] < area.width - used {
        start -= 1;
        used += widths[start] + 1;
    }
    let mut x = area.x;
    for index in start..app.tabs.len() {
        let available = area.right().saturating_sub(x);
        if index > active && available < MIN_TAB_WIDTH {
            break;
        }
        let tab = Rect::new(x, area.y, widths[index].min(available), 1);
        let tab_style = if index == active {
            style(palette.ink, palette.accent).add_modifier(Modifier::BOLD)
        } else {
            style(palette.text, palette.bar)
        };

        // Reserve space even when the close button is hidden so titles don't
        // move as the pointer crosses between tabs.
        let mut title = tab;
        let mut close = Rect::ZERO;
        if tab.width >= MIN_TAB_WIDTH {
            title.width -= CLOSE_WIDTH;
            let button = Rect::new(title.right(), tab.y, CLOSE_WIDTH, 1);
            if index == active || app.pointer.is_some_and(|point| tab.contains(point)) {
                close = button;
                let button_style = if app.pointer.is_some_and(|point| button.contains(point)) {
                    style(palette.ink, palette.muted)
                } else {
                    style(palette.text, palette.tab_close)
                };
                label(
                    frame,
                    button,
                    " × ",
                    button_style.add_modifier(Modifier::BOLD),
                );
            } else {
                label(frame, button, "", tab_style);
            }
        }
        label(frame, title, &labels[index], tab_style);
        screen.tabs.push(TabTarget {
            index,
            area: tab,
            close,
        });
        x = tab.right().saturating_add(1);
    }
}
