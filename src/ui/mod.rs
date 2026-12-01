//! Renders the workbench and returns the hit targets for the current frame.
//!
//! Layout and input share the same rectangles, including when terminals are
//! resized or the explorer, tab strip, and editor are scrolled.

mod general;
mod menus;
mod scrollbar;
mod shortcuts;
mod status;
mod tabs;
mod text;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Position, Rect},
    style::{Color, Modifier, Style},
    widgets::{Block, BorderType, Clear, Paragraph},
};

use crate::{
    app::{
        App, Command, DiscardAction, Focus, GeneralField, Menu, MenuItem, Overlay, file_name,
        reveal,
    },
    editor::text::{clip_line, display_width},
    i18n::{Language, Message},
    settings::BorderColor,
};
pub(crate) use scrollbar::ScrollTarget;
use text::TextLine;

// Use the terminal's default colors on the workbench, including its background
// images or transparency. Popups and selected controls supply their own colors.
const TERMINAL_STYLE: Style = Style::new().fg(Color::Reset).bg(Color::Reset);
const INK: Color = Color::Rgb(0, 0, 0);
const PANE: Color = Color::Rgb(14, 14, 14);
const BAR: Color = Color::Rgb(28, 28, 28);
const TEXT: Color = Color::Rgb(232, 232, 232);
const MUTED: Color = Color::Rgb(170, 170, 170);
const ACCENT: Color = Color::Rgb(218, 218, 218);
const WARNING: Color = Color::Rgb(245, 192, 101);
const SCROLL_THUMB: Color = Color::Rgb(130, 130, 130);
const SCROLL_TRACK: Color = Color::Rgb(74, 74, 74);

/// The visible targets for mouse input; hidden targets have empty rectangles.
#[derive(Default)]
pub(crate) struct Screen {
    pub(crate) menu_buttons: Vec<(Menu, Rect)>,
    pub(crate) explorer: Rect,
    pub(crate) explorer_rows: Rect,
    pub(crate) explorer_scroll: ScrollTarget,
    pub(crate) editor: Rect,
    pub(crate) editor_text: Rect,
    pub(crate) editor_scroll: ScrollTarget,
    pub(crate) tabs: Vec<TabTarget>,
    pub(crate) menu_rows: Vec<(MenuItem, Rect)>,
    pub(crate) general_fields: Vec<GeneralTarget>,
    pub(crate) shortcut_rows: Rect,
    pub(crate) shortcut_scroll: ScrollTarget,
    pub(crate) path_input: Rect,
    pub(crate) accept: Rect,
    pub(crate) cancel: Rect,
}

/// A rendered tab and its separate close button, if visible.
pub(crate) struct TabTarget {
    pub(crate) index: usize,
    pub(crate) area: Rect,
    pub(crate) close: Rect,
}

/// The regions that focus and change an editable General setting.
pub(crate) struct GeneralTarget {
    pub(crate) field: GeneralField,
    pub(crate) area: Rect,
    pub(crate) previous: Rect,
    pub(crate) next: Rect,
}

impl Screen {
    pub(crate) fn tab_at(&self, point: Position) -> Option<&TabTarget> {
        self.tabs.iter().find(|tab| tab.area.contains(point))
    }
}

/// Draws the workbench, then layers the current menu or dialog above it.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App) -> Screen {
    let bounds = frame.area();
    let language = app.language();
    let border = border_color(app.settings.preferences.border_color);
    frame.render_widget(Block::default().style(TERMINAL_STYLE), bounds);
    let [header, workbench, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(bounds);
    let explorer_width = if workbench.width >= 54 {
        (workbench.width / 4).clamp(20, 36)
    } else {
        workbench.width / 3
    };
    let [explorer, editor] =
        Layout::horizontal([Constraint::Length(explorer_width), Constraint::Min(0)])
            .areas(workbench);
    let mut screen = Screen {
        explorer,
        editor,
        ..Screen::default()
    };

    menus::bar(frame, header, language, &app.overlay, &mut screen);
    draw_explorer(frame, app, &mut screen);
    draw_editor(frame, app, &mut screen);
    status::draw(frame, app, footer);

    match &mut app.overlay {
        Overlay::Menu { menu, selected } => {
            menus::dropdown(frame, *menu, *selected, language, border, &mut screen)
        }
        Overlay::General(general) => general::draw(frame, language, general, &mut screen),
        Overlay::Shortcuts { top } => shortcuts::draw(frame, language, border, top, &mut screen),
        Overlay::OpenPath {
            command,
            input,
            left,
        } => {
            let title = if *command == Command::OpenFolder {
                "command-open-folder"
            } else {
                "command-open-file"
            };
            let inner = dialog(frame, (62, 7), &language.text(title), border);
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
            buttons(
                frame,
                row(inner, 3),
                &language.text("button-open"),
                &language.text("button-cancel"),
                &mut screen,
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
                &mut screen,
            );
        }
        Overlay::None => {}
    }
    screen
}

fn draw_explorer(frame: &mut Frame<'_>, app: &mut App, screen: &mut Screen) {
    let focused = app.focus == Focus::Explorer;
    let language = app.language();
    let title = format!(" {} ", language.text("explorer-title"));
    let border = workbench_border(app.settings.preferences.border_color, focused);
    let block = pane(&title, border, TERMINAL_STYLE);
    let inner = block.inner(screen.explorer);
    frame.render_widget(block, screen.explorer);
    screen.explorer_rows = Rect::new(
        inner.x,
        inner.y.saturating_add(1),
        inner.width,
        inner.height.saturating_sub(1),
    );
    let Some(explorer) = &mut app.explorer else {
        label(
            frame,
            row(inner, 0),
            &language.text("explorer-no-folder"),
            TERMINAL_STYLE.add_modifier(Modifier::DIM),
        );
        label(
            frame,
            row(inner, 1),
            &language.text("explorer-open-hint"),
            TERMINAL_STYLE.add_modifier(Modifier::DIM),
        );
        return;
    };

    let title = format!(" {}", file_name(&explorer.root));
    label(
        frame,
        row(inner, 0),
        &title,
        TERMINAL_STYLE.add_modifier(Modifier::BOLD),
    );
    let height = usize::from(screen.explorer_rows.height);
    explorer.prepare_view(height);
    let last = explorer.rows.len().saturating_sub(height.max(1));
    if last > 0 && height >= 2 && screen.explorer_rows.width >= 4 {
        screen.explorer_rows.width -= 2;
        let rows = screen.explorer_rows;
        screen.explorer_scroll = scrollbar::draw(
            frame,
            Rect::new(rows.right(), rows.y, 1, rows.height),
            explorer.top,
            last,
            TERMINAL_STYLE.fg(SCROLL_THUMB),
            TERMINAL_STYLE.fg(SCROLL_TRACK),
        );
    }
    let area = screen.explorer_rows;
    if explorer.rows.is_empty() {
        label(
            frame,
            row(area, 0),
            &language.text("explorer-empty"),
            TERMINAL_STYLE.add_modifier(Modifier::DIM),
        );
        return;
    }
    for (line, entry) in explorer
        .rows
        .iter()
        .skip(explorer.top)
        .take(height)
        .enumerate()
    {
        let selected = explorer.top + line == explorer.selected;
        let row_style = if selected && focused {
            style(INK, ACCENT)
        } else if entry.directory {
            TERMINAL_STYLE.add_modifier(Modifier::BOLD)
        } else {
            TERMINAL_STYLE
        };
        let indent = " ".repeat(
            entry
                .depth
                .saturating_mul(2)
                .min(usize::from(area.width.saturating_sub(3))),
        );
        let marker = match (entry.directory, entry.expanded) {
            (true, true) => "v ",
            (true, false) => "> ",
            (false, _) => "  ",
        };
        let text = format!(" {indent}{marker}{}", file_name(&entry.path));
        label(frame, row(area, line as u16), &text, row_style);
    }
}

fn draw_editor(frame: &mut Frame<'_>, app: &mut App, screen: &mut Screen) {
    let focused = app.focus == Focus::Editor;
    let language = app.language();
    let title = format!(" {} ", language.text("editor-title"));
    let border = workbench_border(app.settings.preferences.border_color, focused);
    let block = pane(&title, border, TERMINAL_STYLE);
    let inner = block.inner(screen.editor);
    frame.render_widget(block, screen.editor);
    tabs::draw(frame, app, row(inner, 0), screen);

    let show_cursor = focused && matches!(app.overlay, Overlay::None);
    let Some(tab) = app.active_tab_mut() else {
        label(
            frame,
            row(inner, 2),
            &language.text("editor-empty"),
            TERMINAL_STYLE,
        );
        label(
            frame,
            row(inner, 3),
            &language.text("editor-open-hint"),
            TERMINAL_STYLE.add_modifier(Modifier::DIM),
        );
        return;
    };

    let total = tab.document.buffer.line_count();
    let digits = total.ilog10() as u16 + 1;
    let gutter = (digits + 2).min(inner.width.saturating_sub(1));
    let text_width = inner.width.saturating_sub(gutter);
    let text_height = inner.height.saturating_sub(1);
    let height = usize::from(text_height);
    let last = total.saturating_sub(height.max(1));
    let show_scrollbar = last > 0 && text_height >= 2 && text_width >= 3;
    // Keep one blank cell between the scrollbar and the panel's right border.
    let scrollbar_space = if show_scrollbar { 2 } else { 0 };
    screen.editor_text = Rect::new(
        inner.x + gutter,
        inner.y.saturating_add(1),
        text_width - scrollbar_space,
        text_height,
    );
    let text_area = screen.editor_text;
    let width = usize::from(text_area.width);
    if height > 0 {
        // A resized viewport or a shorter file may expose more of the buffer.
        tab.top = tab.top.min(last);
    }
    tab.prepare_view(height, width);
    if show_scrollbar {
        screen.editor_scroll = scrollbar::draw(
            frame,
            Rect::new(text_area.right(), text_area.y, 1, text_height),
            tab.top,
            last,
            TERMINAL_STYLE.fg(SCROLL_THUMB),
            TERMINAL_STYLE.fg(SCROLL_TRACK),
        );
    }
    let syntax = tab.syntax.as_mut().filter(|_| height > 0 && width > 0);
    let syntax = syntax.and_then(|syntax| {
        syntax
            .prepare(&mut tab.document.buffer, tab.top + height)
            .then_some(&*syntax)
    });
    let (cursor_row, cursor_column) = tab.document.buffer.position();
    let buffer = &tab.document.buffer;
    let selection = buffer.selection();
    for (index, (start, line)) in buffer.lines().skip(tab.top).take(height).enumerate() {
        let row_index = tab.top + index;
        let active_row = focused && cursor_row == row_index;
        let number_style = TERMINAL_STYLE.add_modifier(if active_row {
            Modifier::BOLD
        } else {
            Modifier::DIM
        });
        let number_area = Rect::new(inner.x, text_area.y + index as u16, gutter, 1);
        let number = format!("{:>width$}  ", row_index + 1, width = usize::from(digits));
        label(frame, number_area, &number, number_style);
        TextLine {
            text: line,
            start,
            has_ending: row_index + 1 < total,
            selection: selection.as_ref(),
            syntax: syntax.map_or(&[], |syntax| syntax.line(row_index)),
            left: tab.left,
            base: TERMINAL_STYLE,
        }
        .draw(frame, row(text_area, index as u16));
    }
    if show_cursor
        && let (Some(x), Some(y)) = (
            cursor_column.checked_sub(tab.left),
            cursor_row.checked_sub(tab.top),
        )
        && x < width
        && y < height
    {
        frame.set_cursor_position((text_area.x + x as u16, text_area.y + y as u16));
    }
}

fn dialog(frame: &mut Frame<'_>, size: (u16, u16), title: &str, border: Color) -> Rect {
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

fn settings_dialog(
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

fn popup(frame: &mut Frame<'_>, area: Rect, title: &str, border: Color) -> Rect {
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

fn popup_content(area: Rect) -> Rect {
    area.inner(Margin::new(if area.width >= 32 { 2 } else { 0 }, 0))
}

fn buttons(frame: &mut Frame<'_>, area: Rect, accept: &str, cancel: &str, screen: &mut Screen) {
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

fn pane(title: &str, border: Style, base: Style) -> Block<'_> {
    Block::bordered()
        .title(title)
        .border_style(border)
        .style(base)
}

fn workbench_border(color: BorderColor, focused: bool) -> Style {
    let border = Style::new().fg(border_color(color));
    if focused {
        border
    } else {
        border.add_modifier(Modifier::DIM)
    }
}

fn border_color(color: BorderColor) -> Color {
    match color {
        BorderColor::Gray => ACCENT,
        BorderColor::Pink => Color::Rgb(244, 155, 204),
        BorderColor::Green => Color::Rgb(132, 219, 150),
        BorderColor::Red => Color::Rgb(244, 119, 119),
        BorderColor::Blue => Color::Rgb(121, 177, 250),
        BorderColor::Purple => Color::Rgb(190, 149, 249),
        BorderColor::Orange => Color::Rgb(247, 163, 98),
        BorderColor::Yellow => Color::Rgb(246, 214, 113),
        BorderColor::Cyan => Color::Rgb(105, 215, 222),
    }
}

fn row(area: Rect, index: u16) -> Rect {
    Rect::new(
        area.x,
        area.y.saturating_add(index),
        area.width,
        u16::from(index < area.height),
    )
}

fn style(foreground: Color, background: Color) -> Style {
    Style::new().fg(foreground).bg(background)
}

/// Clips untrusted filenames and status text before they reach the terminal.
fn label(frame: &mut Frame<'_>, area: Rect, text: &str, style: Style) {
    if area.height > 0 {
        frame.render_widget(
            Paragraph::new(clip_line(text, 0, usize::from(area.width))).style(style),
            area,
        );
    }
}
