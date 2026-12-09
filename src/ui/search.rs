//! Draws project search below the Explorer header and records its hit targets.

use ratatui::{
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::{App, Focus, OPEN_FOLDER_ICON, Overlay, SearchAction, SearchMode, file_name},
    editor::text::{clip_line, display_width_from, visible_graphemes},
    i18n::Message,
};

use super::{Axis, Screen, UiFrame, dialogs::field, label, pane_scrollbar, row, style};

pub(super) fn draw(
    frame: &mut UiFrame<'_, '_>,
    app: &mut App,
    screen: &mut Screen,
    area: Rect,
    show_scrollbar: bool,
) {
    let palette = frame.palette;
    let language = app.language();
    let focused = app.focus == Focus::Explorer && matches!(app.overlay, Overlay::None);
    screen.search_input = row(area, 0);
    field(
        frame,
        screen.search_input,
        &app.search.input,
        &mut app.search.left,
        focused,
    );
    if app.search.input.as_str().is_empty() {
        let mut hint = screen.search_input;
        if focused && hint.width > 0 {
            hint.x += 1;
            hint.width -= 1;
        }
        label(
            frame,
            hint,
            &language.text("search-placeholder"),
            style(palette.muted, palette.bar),
        );
    }

    let mut controls = row(area, 1);
    if !controls.is_empty() {
        controls.width -= 1;
        let close = Rect::new(controls.right(), controls.y, 1, 1);
        draw_button(frame, app, screen, close, SearchAction::Close, "×", false);
        let options = app.search.options;
        let mode = language.text(if controls.width >= 20 {
            options.mode.label()
        } else {
            options.mode.short_label()
        });
        for (action, text, active) in [
            (SearchAction::Mode, mode.as_ref(), false),
            (SearchAction::MatchCase, " Aa ", options.case_sensitive),
            (SearchAction::WholeWord, " ab ", options.whole_word),
            (SearchAction::Regex, " .* ", options.regex),
        ] {
            let width = display_width_from(text, 0) as u16;
            if width > controls.width
                || (options.mode == SearchMode::Paths
                    && matches!(action, SearchAction::WholeWord | SearchAction::Regex))
            {
                continue;
            }
            let button = Rect::new(controls.x, controls.y, width, 1);
            draw_button(frame, app, screen, button, action, text, active);
            controls.x += width;
            controls.width -= width;
        }
    }

    let search = &mut app.search;
    let count = search.results.matches.len();
    let status = if let Some(error) = &search.error {
        error.render(language)
    } else if search.pending() {
        language.text("search-pending")
    } else if search.input.as_str().trim().is_empty() {
        language.text("search-empty-query")
    } else if count == 0 {
        language.text("search-no-results")
    } else {
        Message::new(if search.results.limited {
            "search-results-limited"
        } else {
            "search-results"
        })
        .with("count", count)
        .render(language)
    };
    label(
        frame,
        row(area, 2),
        &status,
        palette.canvas().fg(if search.error.is_some() {
            palette.warning
        } else {
            palette.muted
        }),
    );

    let mut results = Rect::new(
        area.x,
        area.y + area.height.min(3),
        area.width,
        area.height.saturating_sub(3),
    );
    if results.is_empty() {
        return;
    }
    let height = usize::from(results.height);
    let last = count.saturating_sub(height);
    search.prepare_view(results.height);
    if results.width > 1 && last > 0 {
        results.width -= 1;
        if show_scrollbar && results.height >= 2 {
            screen.search_scroll = pane_scrollbar(
                frame,
                Rect::new(results.right(), results.y, 1, results.height),
                Axis::Vertical,
                search.top,
                last,
            );
        }
    }
    screen.search_results = results;
    let width = usize::from(results.width);
    for (offset, hit) in search
        .results
        .matches
        .iter()
        .skip(search.top)
        .take(height)
        .enumerate()
    {
        let selected = search.top + offset == search.selected;
        let base = palette
            .selected_surface(palette.canvas(), selected)
            .fg(if selected {
                palette.selection_text
            } else {
                palette.text
            });
        let spans = if let Some(text) = &hit.text {
            let name = file_name(&hit.path);
            // Keep some space for the matching text in a narrow Explorer.
            let line_number = format!(":{} ", text.row + 1);
            let name_width = (width / 2).saturating_sub(line_number.len());
            let name = if name_width > 0 && display_width_from(&name, 0) > name_width {
                format!("{}…", clip_line(&name, 0, name_width - 1))
            } else {
                clip_line(&name, 0, name_width)
            };
            let location = format!("{name}{line_number}");
            let prefix_width = display_width_from(&location, 0);
            let mut matched = String::new();
            let mut context = String::new();
            for (byte, grapheme) in visible_graphemes(&text.preview, prefix_width, 0, width) {
                if byte < text.bytes.len() {
                    matched.push_str(&grapheme);
                } else {
                    context.push_str(&grapheme);
                }
            }
            vec![
                Span::styled(
                    location,
                    base.fg(if selected {
                        palette.selection_text
                    } else {
                        palette.muted
                    }),
                ),
                Span::styled(
                    matched,
                    base.fg(if selected {
                        palette.selection_text
                    } else {
                        palette.accent
                    })
                    .add_modifier(Modifier::BOLD),
                ),
                Span::styled(context, base),
            ]
        } else {
            let marker = if hit.directory {
                OPEN_FOLDER_ICON
            } else {
                "▤ "
            };
            let path = format!("{marker}{}", hit.path.display());
            vec![Span::styled(clip_line(&path, 0, width), base)]
        };
        frame.render_widget(
            Paragraph::new(Line::from(spans)).style(base),
            row(results, offset as u16),
        );
    }
}

/// Uses the same hover colors as the Explorer toolbar.
fn draw_button(
    frame: &mut UiFrame<'_, '_>,
    app: &App,
    screen: &mut Screen,
    area: Rect,
    action: SearchAction,
    text: &str,
    active: bool,
) {
    let palette = frame.palette;
    let colors = if app.pointer.is_some_and(|point| area.contains(point)) {
        style(palette.ink, palette.muted)
    } else if active {
        palette.selected_text().add_modifier(Modifier::BOLD)
    } else {
        style(palette.text, palette.bar)
    };
    label(frame, area, text, colors);
    screen.search_buttons.push((action, area));
}
