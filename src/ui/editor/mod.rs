//! Draws editor groups, source text, previews, and editor-specific controls.
//!
//! Each group shares its document with the application and reports its own
//! viewport geometry. Git comparisons replace the source views when open.
//! The recorded text rectangles exclude gutters and scrollbars so pointer
//! effects are measured in the same cells as the rendered text.

mod comparison;
pub(super) mod find;
pub(super) mod image;
mod line_markers;
mod markdown;
mod tabs;

use ratatui::{
    layout::{Constraint, Layout, Position, Rect},
    style::Modifier,
    widgets::Clear,
};

use crate::{
    app::{App, EditorSide, Focus, ImageState, Overlay, Tab},
    editor::text::{display_width, leading_indent},
    settings::EditingOption,
};

use super::{
    Axis, EditorViewTarget, ImageTarget, Screen, UiFrame, label, pane, pane_scrollbar, row, style,
    text::TextLine,
};
pub(crate) use markdown::{MarkdownAnchor, MarkdownPreview};

const EDITOR_TOOLBAR_BUTTON_WIDTH: u16 = 3;

/// Minimum terminal width of one source pane in a split editor.
pub(crate) const MIN_SPLIT_EDITOR_WIDTH: u16 = 12;

/// Draws the editor and records the active views and their input targets.
pub(super) fn draw(frame: &mut UiFrame<'_, '_>, app: &mut App, screen: &mut Screen) {
    let palette = frame.palette;
    let focused = app.focus == Focus::Editor;
    let language = app.language();
    let title = format!(" {} ", language.text("editor-title"));
    let border = palette.workbench_border(app.settings.preferences.border_color, focused);
    let block = pane(&title, border, palette.canvas());
    let inner = block.inner(screen.editor);
    frame.render_widget(block, screen.editor);
    if let Some(comparison) = &mut app.git.comparison {
        let show_numbers = app
            .settings
            .preferences
            .editing
            .enabled(EditingOption::LineNumbers);
        comparison::draw(
            frame,
            comparison,
            inner,
            language,
            border,
            show_numbers,
            screen,
        );
        return;
    }
    let split_button_visible = app.active_tab_index().is_some()
        && (app.split_active.is_some()
            || inner.width > MIN_SPLIT_EDITOR_WIDTH * 2 + EDITOR_TOOLBAR_BUTTON_WIDTH);
    let mut tab_area = row(inner, 0);
    if split_button_visible && !tab_area.is_empty() {
        let width = EDITOR_TOOLBAR_BUTTON_WIDTH.min(tab_area.width);
        let symbol = if app.split_active.is_some() {
            " × "
        } else {
            " ◫ "
        };
        screen.editor_split_button =
            editor_toolbar_button(frame, &mut tab_area, app.pointer, symbol, width);
    }
    if app.active_is_markdown() {
        let min_width = EDITOR_TOOLBAR_BUTTON_WIDTH + tabs::MIN_TAB_WIDTH;
        if inner.width > MIN_SPLIT_EDITOR_WIDTH * 2
            && tab_area.width >= min_width + EDITOR_TOOLBAR_BUTTON_WIDTH
        {
            let symbol = if app.editor_side == EditorSide::Primary {
                " ⇥ "
            } else {
                " ⇤ "
            };
            screen.markdown_side_button = editor_toolbar_button(
                frame,
                &mut tab_area,
                app.pointer,
                symbol,
                EDITOR_TOOLBAR_BUTTON_WIDTH,
            );
        }
        if tab_area.width >= min_width {
            let symbol = if app.editor_is_preview(app.editor_side) {
                "< >"
            } else {
                " ⌕ "
            };
            screen.markdown_preview_button = editor_toolbar_button(
                frame,
                &mut tab_area,
                app.pointer,
                symbol,
                EDITOR_TOOLBAR_BUTTON_WIDTH,
            );
        }
    }
    tabs::draw(frame, app, tab_area, screen);

    if inner.height <= 1 || inner.width == 0 {
        return;
    }
    let body = Rect::new(inner.x, inner.y + 1, inner.width, inner.height - 1);
    if app.split_active.is_some() && body.width > MIN_SPLIT_EDITOR_WIDTH * 2 && body.height > 0 {
        let available = body.width - 1;
        let maximum = available - MIN_SPLIT_EDITOR_WIDTH;
        let left_width = app
            .editor_split_width
            .unwrap_or(available / 2)
            .clamp(MIN_SPLIT_EDITOR_WIDTH, maximum);
        let [primary, divider, secondary] = Layout::horizontal([
            Constraint::Length(left_width),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(body);
        screen.editor_split_divider = Rect::new(divider.x, body.y, 1, body.height);
        for y in body.top()..body.bottom() {
            label(
                frame,
                row(screen.editor_split_divider, y - body.y),
                "│",
                border,
            );
        }
        // Prepare the source viewport before the linked preview, whichever side it is on.
        let [(first, first_area), (second, second_area)] =
            if app.markdown_source(EditorSide::Primary).is_some() {
                [
                    (EditorSide::Secondary, secondary),
                    (EditorSide::Primary, primary),
                ]
            } else {
                [
                    (EditorSide::Primary, primary),
                    (EditorSide::Secondary, secondary),
                ]
            };
        let restored = if app.markdown_source(second) == Some(first) {
            app.markdown_preview(second).and_then(|(preview, buffer)| {
                preview.restored_anchor(buffer, second_area, palette.theme)
            })
        } else {
            None
        };
        draw_editor_view(frame, app, first, first_area, restored, screen);
        draw_editor_view(frame, app, second, second_area, None, screen);
    } else {
        let side = if app.split_active.is_some() {
            app.editor_side
        } else {
            EditorSide::Primary
        };
        draw_editor_view(frame, app, side, body, None, screen);
    }

    let active_side = app.editor_side;
    if let Some((text, scroll, horizontal, left_limit)) = screen
        .editor_view(active_side)
        .or_else(|| screen.editor_views.first())
        .map(|view| (view.text, view.scroll, view.horizontal, view.left_limit))
    {
        screen.editor_text = text;
        screen.editor_scroll = scroll;
        screen.editor_horizontal = horizontal;
        screen.editor_left_limit = left_limit;
    }
}

fn editor_toolbar_button(
    frame: &mut UiFrame<'_, '_>,
    tabs: &mut Rect,
    pointer: Option<Position>,
    text: &str,
    width: u16,
) -> Rect {
    let palette = frame.palette;
    tabs.width -= width;
    let target = Rect::new(tabs.right(), tabs.y, width, tabs.height);
    let color = if pointer.is_some_and(|point| target.contains(point)) {
        style(palette.ink, palette.muted)
    } else {
        style(palette.text, palette.bar)
    };
    label(frame, target, text, color);
    target
}

/// Draws one editor group and records its targets in the current frame.
///
/// Source and preview share the pane but report different hit targets. A
/// source view measures text after reserving gutter and scrollbar space, so
/// toggling scrollbar visibility does not change where lines wrap.
fn draw_editor_view(
    frame: &mut UiFrame<'_, '_>,
    app: &mut App,
    side: EditorSide,
    area: Rect,
    restored: Option<MarkdownAnchor>,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let base = palette.canvas();
    let area = if side == app.editor_side && matches!(app.overlay, Overlay::Find(_)) {
        let (popup, source) = find::reserve(area);
        screen.find_popup = popup;
        source
    } else {
        area
    };
    let mut target = EditorViewTarget {
        side,
        area,
        ..EditorViewTarget::default()
    };
    let Some(index) = app.editor_tab_index(side) else {
        if area.height > 0 {
            label(
                frame,
                row(area, 0),
                &app.language().text("editor-empty"),
                base,
            );
        }
        if area.height > 1 {
            label(
                frame,
                row(area, 1),
                &crate::i18n::Message::new("editor-open-hint")
                    .with("open", app.settings.shortcuts.display("command-open-file"))
                    .with("menu", app.settings.shortcuts.display("shortcut-menu"))
                    .render(app.language()),
                base.fg(palette.muted),
            );
        }
        screen.editor_views.push(target);
        return;
    };
    let focused = app.focus == Focus::Editor
        && app.editor_side == side
        && matches!(app.overlay, Overlay::None);
    let show_scrollbars = app.show_editor_scrollbars(side, area);
    let show_cursor = focused;
    let language = app.language();
    let source = app.markdown_source(side).and_then(|side| {
        let view = screen.editor_view(side)?;
        if view.text.is_empty() {
            return None;
        }
        app.markdown_source_anchor(side, view.text.height)
    });
    if let Some((preview, buffer)) = app.markdown_preview(side) {
        preview.draw(frame, buffer, &mut target, language, focused, source);
        screen.editor_views.push(target);
        return;
    }
    let slot = app.editor_view_slot(side);
    let editing = app.settings.preferences.editing;
    let show_image = matches!(app.overlay, Overlay::None);
    let Some(tab) = app.tabs.get_mut(index) else {
        screen.editor_views.push(target);
        return;
    };
    let tab = match tab {
        Tab::Text(tab) => tab,
        Tab::Image(tab) => {
            if screen.native_images
                && let ImageState::Ready(preview) = &tab.state
            {
                if show_image {
                    screen.image_views.push(ImageTarget {
                        side,
                        area,
                        raster: preview.raster.clone(),
                        background: palette.background,
                    });
                }
            } else {
                image::draw(frame, tab, area, slot, language);
            }
            screen.editor_views.push(target);
            return;
        }
    };

    let buffer = &tab.document.buffer;
    let changes = tab.line_markers.changes(buffer.revision());
    let view = &mut tab.views[slot];
    let total = buffer.line_count();
    let (digits, gutter) = if editing.enabled(EditingOption::LineNumbers) {
        let digits = total.ilog10() as u16 + 1;
        (digits, digits + 2)
    } else {
        // Keep a cell for Git marks when line numbers are hidden.
        (0, 1)
    };
    let gutter = gutter.min(area.width.saturating_sub(1));
    let available = area.width.saturating_sub(gutter);
    // The space stays reserved while the bars are hidden so text doesn't reflow on hover.
    let vertical_space = if available >= 3 { 2 } else { 0 };
    let text_width = available - vertical_space;
    let width = usize::from(text_width);
    let wrap = editing.enabled(EditingOption::WrapLines);
    view.viewport
        .update(buffer, (wrap && width > 0).then_some(width));
    let left_limit = view.viewport.content_width.saturating_sub(width);
    let available_height = area.height;
    let has_horizontal = left_limit > 0 && available_height >= 2 && width >= 2;
    let text_height = available_height - u16::from(has_horizontal);
    let height = usize::from(text_height);
    let last = view.viewport.row_count.saturating_sub(height.max(1));
    if height > 0 {
        view.top = view.top.min(last);
    }
    view.left = view.left.min(left_limit);
    if let Some(anchor) = restored {
        view.follow_markdown(anchor, buffer, text_height);
    } else {
        view.prepare_view(buffer, height, width);
    }
    let end = view.top.saturating_add(height).min(view.viewport.row_count);
    // Show a source view only once every visible line has its initial colors.
    if end > view.top && !tab.syntax.covers(view.viewport.row(end - 1).line) {
        label(
            frame,
            row(area, 0),
            &language.text("editor-loading"),
            base.fg(palette.muted),
        );
        screen.editor_views.push(target);
        return;
    }

    target.left_limit = left_limit;
    target.text = Rect::new(area.x + gutter, area.y, text_width, text_height);
    let text_area = target.text;
    if vertical_space > 0 && height > 0 {
        let track = Rect::new(text_area.right(), text_area.y, 1, text_height);
        if show_scrollbars && last > 0 && height >= 2 {
            target.scroll = pane_scrollbar(frame, track, Axis::Vertical, view.top, last);
        }
        line_markers::draw_track(frame, track, target.scroll.thumb, &view.viewport, changes);
    }
    if show_scrollbars && has_horizontal {
        target.horizontal = pane_scrollbar(
            frame,
            Rect::new(text_area.x, text_area.bottom(), text_area.width, 1),
            Axis::Horizontal,
            view.left,
            left_limit,
        );
    }
    let syntax = tab.syntax.highlight();
    let (cursor_line, cursor_column) = buffer.position();
    let (cursor_row, cursor_column) = view.viewport.caret(cursor_line, cursor_column);
    let selection = buffer.selection();
    let first_line = view.viewport.row(view.top).line;
    let indent_width = tab.document.indent_width;
    let show_indent_guides = editing.enabled(EditingOption::IndentGuides);
    let mut lines = buffer.lines_from(first_line).peekable();
    let mut logical = first_line;
    for row_index in view.top..end {
        let visual = view.viewport.row(row_index);
        if visual.line != logical {
            lines.next();
            logical = visual.line;
        }
        let Some(&(start, line)) = lines.peek() else {
            break;
        };
        let active_row = focused && cursor_row == row_index;
        let screen_row = row(text_area, (row_index - view.top) as u16);
        let mut area = screen_row;
        if digits > 0 && visual.start == 0 {
            let number_style = if active_row {
                base.add_modifier(Modifier::BOLD)
            } else {
                base.fg(palette.muted)
            };
            let number_area = Rect::new(target.area.x, area.y, gutter, 1);
            let number = format!("{:>width$}  ", visual.line + 1, width = usize::from(digits));
            label(frame, number_area, &number, number_style);
        }
        if gutter > digits {
            line_markers::draw_gutter(
                frame,
                Position::new(text_area.x - 1, area.y),
                visual.line,
                changes,
            );
        }
        let indent = visual.indent as u16;
        area.x += indent;
        area.width -= indent;
        if visual.continues {
            area.width = area
                .width
                .min((visual.end - visual.start).min(usize::from(u16::MAX)) as u16);
        }
        TextLine {
            text: &line[visual.byte_start..visual.byte_end.unwrap_or(line.len())],
            start: start + visual.byte_start,
            line_byte_offset: visual.byte_start,
            column_origin: visual.start,
            has_ending: !visual.continues && visual.line + 1 < total,
            selection: selection.as_ref(),
            syntax: syntax.map_or(&[], |syntax| syntax.line(visual.line)),
            left: if wrap { visual.start } else { view.left },
            base,
        }
        .draw(frame, area);
        if show_indent_guides {
            let (guide_area, guide_left, leading_columns) = if visual.start == 0 {
                (area, view.left, display_width(leading_indent(line)))
            } else {
                (
                    Rect::new(screen_row.x, screen_row.y, indent, 1),
                    0,
                    visual.indent,
                )
            };
            draw_indent_guides(
                frame,
                guide_area,
                guide_left,
                leading_columns,
                indent_width,
                active_row,
            );
        }
    }
    let cursor_column = if wrap {
        cursor_column.min(width.saturating_sub(1))
    } else {
        cursor_column
    };
    if show_cursor
        && let (Some(x), Some(y)) = (
            cursor_column.checked_sub(view.left),
            cursor_row.checked_sub(view.top),
        )
        && x < width
        && y < height
    {
        let caret = Position::new(text_area.x + x as u16, text_area.y + y as u16);
        screen.editor_caret = Some(caret);
        frame.set_cursor_position(caret);
    }
    screen.editor_views.push(target);
}

/// Draws a guide at the start of each full indentation level.
fn draw_indent_guides(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    left: usize,
    leading_columns: usize,
    indent_width: usize,
    active: bool,
) {
    let first = left.div_ceil(indent_width) * indent_width;
    let full_indent = leading_columns - leading_columns % indent_width;
    let end = full_indent.min(left + usize::from(area.width));
    let color = if active {
        frame.palette.active_indent_guide
    } else {
        frame.palette.indent_guide
    };
    for column in (first..end).step_by(indent_width) {
        frame.buffer_mut()[(area.x + (column - left) as u16, area.y)]
            .set_symbol("│")
            .set_fg(color);
    }
}

/// Draws completion choices beneath the rendered source caret.
pub(super) fn draw_completion(frame: &mut UiFrame<'_, '_>, app: &App, screen: &Screen) {
    let palette = frame.palette;
    let (Some(caret), Some((items, selected))) = (screen.editor_caret, app.completion_choices())
    else {
        return;
    };
    let Some(view) = screen.editor_view(app.editor_side) else {
        return;
    };
    let available = view.area;
    let below = available.bottom().saturating_sub(caret.y + 1);
    let above = caret.y.saturating_sub(available.top());
    let height = (items.len() as u16).min(8).min(below.max(above));
    let width = available.width.min(42);
    if width == 0 || height == 0 {
        return;
    }
    let top = if below >= height {
        caret.y + 1
    } else {
        caret.y - height
    };
    let area = Rect::new(caret.x.min(available.right() - width), top, width, height);
    let first = (selected + 1).saturating_sub(usize::from(height));
    frame.render_widget(Clear, area);
    for (offset, item) in items
        .iter()
        .skip(first)
        .take(usize::from(height))
        .enumerate()
    {
        let colors = if first + offset == selected {
            style(palette.ink, palette.accent)
        } else {
            style(palette.text, palette.bar)
        };
        label(
            frame,
            row(area, offset as u16),
            &format!(" {}", item.label()),
            colors,
        );
    }
}
