//! Displays the current file or project path alongside editor status.
//!
//! Paths and transient notices share limited space with file details. Any
//! shortening is for display and does not alter the path used for file I/O.

use std::{borrow::Cow, path::Path};

use ratatui::{
    layout::{Constraint, Layout, Rect},
    widgets::Block,
};

use crate::{
    app::{App, Tab},
    editor::text::{clip_line, display_width},
    i18n::Message,
};

use super::{UiFrame, label};

const MAX_PATH_DISPLAY_WIDTH: usize = 48;

pub(super) fn draw(frame: &mut UiFrame<'_, '_>, app: &App, area: Rect) {
    let palette = frame.palette;
    let base = palette.canvas();
    frame.render_widget(Block::default().style(base), area);
    let language = app.language();
    let active = app.active_tab();
    let conflict = matches!(active, Some(Tab::Text(tab)) if tab.document.disk_conflict);
    let detail = match active {
        None => app
            .explorer
            .as_ref()
            .filter(|explorer| !explorer.languages.is_empty())
            .map_or_else(
                || {
                    Message::new("status-idle-hint")
                        .with("menu", app.settings.shortcuts.display("shortcut-menu"))
                        .with("focus", app.settings.shortcuts.display("shortcut-focus"))
                        .render(language)
                        .into_owned()
                },
                |explorer| explorer.languages.join(", "),
            ),
        Some(Tab::Image(tab)) => super::editor::image::status(tab, language),
        Some(Tab::Text(tab)) => {
            let syntax = if tab.syntax.loading() {
                language.text("editor-loading")
            } else {
                tab.syntax.highlight().map_or_else(
                    || language.text("status-plain-text"),
                    |syntax| Cow::Borrowed(syntax.name()),
                )
            };
            let (row, column) = tab.document.buffer.position();
            let mode = if tab.document.buffer.overwrite_mode() {
                "status-overwrite-mode"
            } else {
                "status-insert-mode"
            };
            let position = Message::new("status-position")
                .with("syntax", syntax)
                .with("row", row + 1)
                .with("column", column + 1)
                .with("mode", language.text(mode).into_owned())
                .render(language);
            if conflict {
                format!("{}  |  {position}", language.text("status-disk-changed"))
            } else {
                position.into_owned()
            }
        }
    };
    let width = (display_width(&detail) + 2).min(usize::from(area.width) * 2 / 3) as u16;
    let [summary, position] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(width)]).areas(area);

    let notice = app.status().map(|message| message.render(language));
    if let Some(path) = app.current_path() {
        let notice_width = notice.as_ref().map_or(0, |text| {
            (display_width(text) + 5).min(usize::from(summary.width / 2)) as u16
        });
        let [location, message] =
            Layout::horizontal([Constraint::Min(0), Constraint::Length(notice_width)])
                .areas(summary);
        let path = format!(" {}", display_path(path));
        let path_width = display_width(&path);
        // Keep long paths from crowding the file position or status messages.
        let available = usize::from(location.width)
            .min(usize::from(area.width / 3))
            .min(MAX_PATH_DISPLAY_WIDTH);
        let location_text = if path_width > available && available > 0 {
            let tail = clip_line(&path, path_width - available + 1, available - 1);
            format!("…{tail}")
        } else {
            path
        };
        label(frame, location, &location_text, base);
        if let Some(notice) = notice {
            label(frame, message, &format!(" | {notice} |"), base);
        }
    } else {
        let text = notice.unwrap_or_else(|| language.text("status-start"));
        label(frame, summary, &format!(" | {text} |"), base);
    }

    label(
        frame,
        position,
        &format!(" {detail} "),
        if conflict {
            base.fg(palette.warning)
        } else {
            base
        },
    );
}

/// Shows familiar drive and UNC paths without changing the path used for I/O.
pub(super) fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};

        if let Some(Component::Prefix(prefix)) = path.components().next() {
            match prefix.kind() {
                Prefix::VerbatimDisk(_) => {
                    if let Some(tail) = text.strip_prefix(r"\\?\") {
                        return tail.to_owned();
                    }
                }
                Prefix::VerbatimUNC(..) => {
                    if let Some(tail) = text.strip_prefix(r"\\?\UNC\") {
                        return format!(r"\\{tail}");
                    }
                }
                _ => {}
            }
        }
    }
    text.into_owned()
}
