//! Draws modal dialogs and menus above the workbench.
//!
//! Each overlay records the same hit targets used by its input handlers.
//! Dialog helpers share framing, buttons, and placement across overlays.
//! Callers use the returned content rectangle to lay out fields inside the
//! border without repeating the terminal-size constraints.

use ratatui::{
    layout::{Constraint, Layout, Margin, Rect},
    style::{Color, Modifier, Style},
    widgets::{BorderType, Clear},
};

use crate::{
    app::{App, Command, DiscardAction, EntryNameAction, Overlay, file_name, reveal},
    editor::text::{TextBuffer, display_width},
    i18n::{Language, Message},
};

use super::status::display_path;
use super::{
    Screen, UiFrame, editing, general, label, menus, pane, row, shortcuts, source_control, style,
    text::TextLine,
};

/// Draws the open overlay and updates its interactive regions.
pub(super) fn draw(frame: &mut UiFrame<'_, '_>, app: &mut App, border: Color, screen: &mut Screen) {
    let language = app.language();
    let palette = frame.palette;
    let keymap = &app.settings.shortcuts;
    match &mut app.overlay {
        Overlay::Menu { menu, selected } => {
            menus::dropdown(frame, *menu, *selected, language, border, keymap, screen)
        }
        Overlay::General(general) => general::draw(
            frame,
            language,
            general,
            &keymap.display("shortcut-cancel"),
            screen,
        ),
        Overlay::Editing(editing) => editing::draw(
            frame,
            language,
            editing,
            &keymap.display("shortcut-cancel"),
            screen,
        ),
        Overlay::Shortcuts(editor) => {
            shortcuts::draw(frame, language, border, editor, keymap, screen)
        }
        Overlay::Find(find) => {
            super::editor::find::draw(frame, find, language, border, keymap, app.pointer, screen)
        }
        Overlay::OpenPath {
            command,
            input,
            left,
            ..
        } => {
            let title = if *command == Command::OpenFolder {
                "command-open-folder"
            } else {
                "command-open-file"
            };
            let inner = dialog(frame, (72, 7), &language.text(title), border);
            label(
                frame,
                row(inner, 0),
                &Message::new("path-hint")
                    .with("browse", keymap.display("button-browse"))
                    .render(language),
                style(palette.muted, palette.pane),
            );
            screen.path_input = row(inner, 1);
            field(frame, screen.path_input, input, left, true);
            path_buttons(
                frame,
                row(inner, 3),
                &language.text("button-open"),
                &language.text("button-browse"),
                &language.text("button-cancel"),
                border,
                screen,
            );
        }
        Overlay::ExplorerMenu {
            target,
            anchor,
            selected,
        } => {
            menus::explorer_menu(frame, target, *anchor, *selected, language, border, screen);
        }
        Overlay::EntryName {
            action,
            input,
            left,
            error,
        } => {
            let (title, hint, accept) = match action {
                EntryNameAction::Create { kind, folder } => (
                    kind.title(),
                    Message::new("explorer-create-in").with("folder", display_path(folder)),
                    "button-create",
                ),
                EntryNameAction::Rename(target) => (
                    "explorer-rename",
                    Message::new("explorer-rename-hint")
                        .with("name", file_name(&target.path).into_owned()),
                    "explorer-rename",
                ),
            };
            // Center the creation form over the editor so the pending tree row stays visible.
            let bounds = if matches!(action, EntryNameAction::Create { .. })
                && screen.editor.width >= 17
                && screen.editor.height >= 7
            {
                screen.editor
            } else {
                frame.area()
            };
            let inner = dialog_in(frame, bounds, (72, 7), &language.text(title), border);
            label(
                frame,
                row(inner, 0),
                &hint.render(language),
                style(palette.muted, palette.pane),
            );
            screen.path_input = row(inner, 1);
            field(frame, screen.path_input, input, left, true);
            if let Some(error) = error {
                label(
                    frame,
                    row(inner, 2),
                    &error.render(language),
                    style(palette.warning, palette.pane),
                );
            }
            buttons(
                frame,
                row(inner, 3),
                &language.text(accept),
                &language.text("button-cancel"),
                border,
                screen,
            );
        }
        Overlay::DeleteEntry {
            target,
            dirty,
            error,
        } => {
            let title = language.text("explorer-delete");
            let inner = dialog(frame, (76, 7), &title, border);
            let question = Message::new(if target.directory {
                "explorer-delete-folder"
            } else {
                "explorer-delete-file"
            })
            .with("name", file_name(&target.path).into_owned());
            label(
                frame,
                row(inner, 0),
                &question.render(language),
                style(palette.warning, palette.pane),
            );
            if *dirty {
                label(
                    frame,
                    row(inner, 1),
                    &language.text("explorer-delete-unsaved"),
                    style(palette.warning, palette.pane),
                );
            }
            if let Some(error) = error {
                label(
                    frame,
                    row(inner, 2),
                    &error.render(language),
                    style(palette.warning, palette.pane),
                );
            } else {
                let key = keymap.discard_key(language);
                let hint = Message::new("explorer-delete-hint").with("key", key);
                label(
                    frame,
                    row(inner, 2),
                    &hint.render(language),
                    style(palette.muted, palette.pane),
                );
            }
            buttons(
                frame,
                row(inner, 3),
                &title,
                &language.text("button-cancel"),
                border,
                screen,
            );
        }
        Overlay::ConfirmDiscard(action) => {
            let question = match *action {
                DiscardAction::Quit => Message::new("quit-question"),
                DiscardAction::CloseTab(index) => Message::new("close-tab-question")
                    .with("file", file_name(app.tabs[index].path()).into_owned()),
                DiscardAction::CloseAllTabs => Message::new("close-all-tabs-question"),
                DiscardAction::SwitchProject => Message::new("switch-project-question"),
            };
            let inner = dialog(frame, (76, 7), &language.text("discard-title"), border);
            label(
                frame,
                row(inner, 0),
                &question.render(language),
                style(palette.warning, palette.pane),
            );
            label(
                frame,
                row(inner, 1),
                &Message::new("discard-hint")
                    .with("discard", keymap.discard_key(language))
                    .with("cancel", keymap.display("shortcut-cancel"))
                    .render(language),
                style(palette.muted, palette.pane),
            );
            buttons(
                frame,
                row(inner, 3),
                &language.text("button-discard"),
                &language.text("button-cancel"),
                border,
                screen,
            );
        }
        Overlay::Git(git) => {
            source_control::draw_dialog(frame, git, language, border, keymap, screen)
        }
        Overlay::None => {}
    }
}

/// Renders a single-line text field, keeping its caret visible when focused.
pub(super) fn field(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    input: &TextBuffer,
    left: &mut usize,
    focused: bool,
) {
    if area.is_empty() {
        return;
    }
    let (_, column) = input.position();
    *left = reveal(*left, column, usize::from(area.width));
    TextLine {
        text: input.as_str(),
        start: 0,
        line_byte_offset: 0,
        column_origin: 0,
        has_ending: false,
        selection: input.selection().as_ref(),
        syntax: &[],
        left: *left,
        base: style(frame.palette.text, frame.palette.bar),
    }
    .draw(frame, area);
    if focused {
        frame.set_cursor_position((area.x + (column - *left) as u16, area.y));
    }
}

/// Centers a dialog of the requested cell size and returns its inner area.
pub(super) fn dialog(
    frame: &mut UiFrame<'_, '_>,
    size: (u16, u16),
    title: &str,
    border: Color,
) -> Rect {
    let bounds = frame.area();
    dialog_in(frame, bounds, size, title, border)
}

fn dialog_in(
    frame: &mut UiFrame<'_, '_>,
    bounds: Rect,
    size: (u16, u16),
    title: &str,
    border: Color,
) -> Rect {
    let width = bounds.width.min(size.0);
    let height = bounds.height.min(size.1);
    let area = Rect::new(
        bounds.x + (bounds.width - width) / 2,
        bounds.y + (bounds.height - height) / 2,
        width,
        height,
    );
    popup(frame, area, title, border)
}

/// Draws a settings dialog with its localized section title and content padding.
pub(super) fn settings_dialog(
    frame: &mut UiFrame<'_, '_>,
    size: (u16, u16),
    language: Language,
    section: &'static str,
    border: Color,
) -> Rect {
    let title = Message::new("settings-page")
        .with("section", language.text(section))
        .render(language);
    popup_content(dialog(frame, size, &title, border))
}

/// Divides a settings row into a label, previous arrow, value, and next arrow.
///
/// Selector widths are capped in terminal cells and shrink together on
/// narrow dialogs, leaving the remaining space for the label.
pub(super) fn settings_selector(area: Rect) -> [Rect; 4] {
    let arrow_width = (area.width / 6).min(3);
    let value_width = (area.width / 2).min(16);
    Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(arrow_width),
        Constraint::Length(value_width),
        Constraint::Length(arrow_width),
    ])
    .areas(area)
}

/// Clears the workbench behind a bordered popup and returns its inner area.
pub(super) fn popup(frame: &mut UiFrame<'_, '_>, area: Rect, title: &str, border: Color) -> Rect {
    frame.render_widget(Clear, area);
    let title = format!(" {title} ");
    let border = Style::new().fg(border);
    let block = pane(
        &title,
        border,
        style(frame.palette.text, frame.palette.pane),
    )
    .border_type(BorderType::Rounded)
    .title_style(border.add_modifier(Modifier::BOLD));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

/// Adds horizontal padding when the popup has room for it.
pub(super) fn popup_content(area: Rect) -> Rect {
    area.inner(Margin::new(if area.width >= 32 { 2 } else { 0 }, 0))
}

/// Draws accept and cancel buttons and records their mouse targets.
pub(super) fn buttons(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    accept: &str,
    cancel: &str,
    border: Color,
    screen: &mut Screen,
) {
    let accept = format!(" {accept} ");
    let cancel = format!(" {cancel} ");
    let [accept_area, _, cancel_area, _] = Layout::horizontal([
        Constraint::Length(display_width(&accept) as u16),
        Constraint::Length(1),
        Constraint::Length(display_width(&cancel) as u16),
        Constraint::Min(0),
    ])
    .areas(area);
    screen.accept = accept_area;
    screen.cancel = cancel_area;
    let palette = frame.palette;
    label(frame, accept_area, &accept, palette.border_button(border));
    label(
        frame,
        cancel_area,
        &cancel,
        style(palette.text, palette.bar),
    );
}

fn path_buttons(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    accept: &str,
    browse: &str,
    cancel: &str,
    border: Color,
    screen: &mut Screen,
) {
    let accept = format!(" {accept} ");
    let browse = format!(" {browse} ");
    let cancel = format!(" {cancel} ");
    let [accept_area, _, browse_area, _, cancel_area, _] = Layout::horizontal([
        Constraint::Length(display_width(&accept) as u16),
        Constraint::Length(1),
        Constraint::Length(display_width(&browse) as u16),
        Constraint::Length(1),
        Constraint::Length(display_width(&cancel) as u16),
        Constraint::Min(0),
    ])
    .areas(area);
    screen.accept = accept_area;
    screen.browse = browse_area;
    screen.cancel = cancel_area;
    let palette = frame.palette;
    label(frame, accept_area, &accept, palette.border_button(border));
    label(
        frame,
        browse_area,
        &browse,
        style(palette.text, palette.bar),
    );
    label(
        frame,
        cancel_area,
        &cancel,
        style(palette.text, palette.bar),
    );
}
