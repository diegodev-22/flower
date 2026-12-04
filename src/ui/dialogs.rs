//! Draws modal dialogs and menus above the workbench.
//!
//! Each overlay records the same hit targets used by its input handlers.
//! Dialog helpers share framing, buttons, and placement across overlays.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Color, Modifier, Style},
    widgets::{BorderType, Clear},
};

use crate::{
    app::{App, Command, DiscardAction, Overlay, file_name, reveal},
    editor::text::display_width,
    i18n::{Language, Message},
};

use super::{
    ACCENT, BAR, INK, MUTED, PANE, Screen, TEXT, WARNING, general, label, menus, pane, row,
    shortcuts, source_control, style, text::TextLine,
};

/// Draws the open overlay and updates its interactive regions.
pub(super) fn draw(frame: &mut Frame<'_>, app: &mut App, border: Color, screen: &mut Screen) {
    let language = app.language();
    match &mut app.overlay {
        Overlay::Menu { menu, selected } => {
            menus::dropdown(frame, *menu, *selected, language, border, screen)
        }
        Overlay::General(general) => general::draw(frame, language, general, screen),
        Overlay::Editing { wrap_lines } => {
            let inner = settings_dialog(frame, (50, 7), language, "settings-editing", border);
            let toggle = row(inner, u16::from(inner.height >= 4));
            let mark = if *wrap_lines { "[x]" } else { "[ ]" };
            let text = format!(" {mark} {} ", language.text("settings-wrap-lines"));
            let toggle = Rect {
                width: toggle.width.min(display_width(&text) as u16),
                ..toggle
            };
            label(frame, toggle, &text, style(TEXT, BAR));
            screen.wrap_toggle = toggle;
            if inner.height >= 2 {
                buttons(
                    frame,
                    row(inner, inner.height - 1 - u16::from(inner.height >= 4)),
                    &language.text("button-apply"),
                    &format!("{} [Esc]", language.text("button-cancel")),
                    screen,
                );
            }
        }
        Overlay::Shortcuts { top } => shortcuts::draw(frame, language, border, top, screen),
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
                &language.text("path-hint"),
                style(MUTED, PANE),
            );
            screen.path_input = row(inner, 1);
            let (_, column) = input.position();
            if screen.path_input.width > 0 && screen.path_input.height > 0 {
                *left = reveal(*left, column, usize::from(screen.path_input.width));
                TextLine {
                    text: input.as_str(),
                    start: 0,
                    line_byte_offset: 0,
                    column_origin: 0,
                    has_ending: false,
                    selection: input.selection().as_ref(),
                    syntax: &[],
                    left: *left,
                    base: style(TEXT, BAR),
                }
                .draw(frame, screen.path_input);
                frame.set_cursor_position((
                    screen.path_input.x + (column - *left) as u16,
                    screen.path_input.y,
                ));
            }
            path_buttons(
                frame,
                row(inner, 3),
                &language.text("button-open"),
                &language.text("button-browse"),
                &language.text("button-cancel"),
                screen,
            );
        }
        Overlay::ConfirmDiscard(action) => {
            let question = match *action {
                DiscardAction::Quit => Message::new("quit-question"),
                DiscardAction::CloseTab(index) => Message::new("close-tab-question").with(
                    "file",
                    file_name(&app.tabs[index].document.path).into_owned(),
                ),
                DiscardAction::CloseAllTabs => Message::new("close-all-tabs-question"),
                DiscardAction::SwitchProject => Message::new("switch-project-question"),
            };
            let inner = dialog(frame, (76, 7), &language.text("discard-title"), border);
            label(
                frame,
                row(inner, 0),
                &question.render(language),
                style(WARNING, PANE),
            );
            label(
                frame,
                row(inner, 1),
                &language.text("discard-hint"),
                style(MUTED, PANE),
            );
            buttons(
                frame,
                row(inner, 3),
                &language.text("button-discard"),
                &language.text("button-cancel"),
                screen,
            );
        }
        Overlay::Git(git) => source_control::draw_dialog(frame, git, language, border, screen),
        Overlay::None => {}
    }
}

/// Centers a dialog of the requested cell size and returns its inner area.
pub(super) fn dialog(frame: &mut Frame<'_>, size: (u16, u16), title: &str, border: Color) -> Rect {
    let bounds = frame.area();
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
    frame: &mut Frame<'_>,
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

/// Clears the workbench behind a bordered popup and returns its inner area.
pub(super) fn popup(frame: &mut Frame<'_>, area: Rect, title: &str, border: Color) -> Rect {
    frame.render_widget(Clear, area);
    let title = format!(" {title} ");
    let border = Style::new().fg(border);
    let block = pane(&title, border, style(TEXT, PANE))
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
    frame: &mut Frame<'_>,
    area: Rect,
    accept: &str,
    cancel: &str,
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
    label(frame, accept_area, &accept, style(INK, ACCENT));
    label(frame, cancel_area, &cancel, style(TEXT, BAR));
}

fn path_buttons(
    frame: &mut Frame<'_>,
    area: Rect,
    accept: &str,
    browse: &str,
    cancel: &str,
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
    label(frame, accept_area, &accept, style(INK, ACCENT));
    label(frame, browse_area, &browse, style(TEXT, BAR));
    label(frame, cancel_area, &cancel, style(TEXT, BAR));
}
