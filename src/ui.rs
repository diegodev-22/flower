//! Renders the workbench and returns the hit targets for the current frame.
//!
//! Layout and input share the same rectangles, including when terminals are
//! resized or the explorer, tab strip, and editor are scrolled.

mod text;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    widgets::{Block, Clear, Paragraph},
};

use crate::{
    app::{App, Command, Focus, Overlay, file_name, reveal},
    editor::text::{clip_line, display_width},
    i18n::{Language, Message},
};
use text::TextLine;

// Use neutral grays to distinguish surfaces while keeping the editor black.
// Focus and selection in the workbench chrome use contrast.
const BACKGROUND: Color = Color::Rgb(0, 0, 0);
const PANE: Color = Color::Rgb(14, 14, 14);
const BAR: Color = Color::Rgb(28, 28, 28);
const TEXT: Color = Color::Rgb(232, 232, 232);
const MUTED: Color = Color::Rgb(170, 170, 170);
const BORDER: Color = Color::Rgb(100, 100, 100);
const ACCENT: Color = Color::Rgb(218, 218, 218);
const WARNING: Color = Color::Rgb(245, 192, 101);

/// The visible targets for mouse input; hidden targets have empty rectangles.
#[derive(Default)]
pub(crate) struct Screen {
    pub(crate) file_button: Rect,
    pub(crate) explorer: Rect,
    pub(crate) explorer_rows: Rect,
    pub(crate) editor: Rect,
    pub(crate) editor_text: Rect,
    pub(crate) tabs: Vec<(usize, Rect)>,
    pub(crate) menu_rows: Vec<(Command, Rect)>,
    pub(crate) path_input: Rect,
    pub(crate) accept: Rect,
    pub(crate) cancel: Rect,
}

/// Draws the workbench, then layers the current menu or dialog above it.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App) -> Screen {
    let bounds = frame.area();
    let language = app.language();
    frame.render_widget(Block::default().style(style(TEXT, BACKGROUND)), bounds);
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

    frame.render_widget(Block::default().style(style(TEXT, BAR)), header);
    let file_label = format!(" {} ", language.text("menu-file"));
    let file_width = (display_width(&file_label) as u16 + 1).min(header.width);
    screen.file_button = Rect::new(header.x, header.y, file_width, header.height);
    let file_style = if matches!(app.overlay, Overlay::Menu { .. }) {
        style(BACKGROUND, ACCENT)
    } else {
        style(TEXT, BAR)
    };
    label(
        frame,
        screen.file_button,
        &file_label,
        file_style.add_modifier(Modifier::BOLD),
    );
    let branding = Rect::new(
        screen.file_button.right(),
        header.y,
        header.width.saturating_sub(file_width),
        header.height,
    );
    label(
        frame,
        branding,
        &format!(" {}", language.text("brand")),
        style(MUTED, BAR),
    );
    draw_explorer(frame, app, &mut screen);
    draw_editor(frame, app, &mut screen);
    draw_status(frame, app, footer);

    match &mut app.overlay {
        Overlay::Menu { selected } => draw_menu(frame, *selected, language, &mut screen),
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
            let inner = dialog(frame, bounds, &language.text(title));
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
                    background: BAR,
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
        Overlay::ConfirmQuit => {
            let inner = dialog(frame, bounds, &language.text("quit-title"));
            label(
                frame,
                row(inner, 0),
                &language.text("quit-question"),
                style(WARNING, PANE),
            );
            label(
                frame,
                row(inner, 1),
                &language.text("quit-hint"),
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
    let block = pane(&title, focused, PANE);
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
            style(MUTED, PANE),
        );
        label(
            frame,
            row(inner, 1),
            &language.text("explorer-open-hint"),
            style(MUTED, PANE),
        );
        return;
    };

    let title = format!(" {}", file_name(&explorer.root));
    label(
        frame,
        row(inner, 0),
        &title,
        style(ACCENT, BAR).add_modifier(Modifier::BOLD),
    );
    let area = screen.explorer_rows;
    let height = usize::from(area.height);
    explorer.prepare_view(height);
    if explorer.rows.is_empty() {
        label(
            frame,
            row(area, 0),
            &language.text("explorer-empty"),
            style(MUTED, PANE),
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
        let color = if entry.directory { ACCENT } else { TEXT };
        let row_style = if selected && focused {
            style(BACKGROUND, ACCENT)
        } else {
            style(color, PANE)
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
    let block = pane(&title, focused, BACKGROUND);
    let inner = block.inner(screen.editor);
    frame.render_widget(block, screen.editor);
    draw_tabs(frame, app, row(inner, 0), screen);

    let show_cursor = focused && matches!(app.overlay, Overlay::None);
    let Some(tab) = app.active_tab_mut() else {
        label(
            frame,
            row(inner, 2),
            &language.text("editor-empty"),
            style(TEXT, BACKGROUND),
        );
        label(
            frame,
            row(inner, 3),
            &language.text("editor-open-hint"),
            style(MUTED, BACKGROUND),
        );
        return;
    };

    let total = tab.document.buffer.line_count();
    let digits = total.ilog10() as u16 + 1;
    let gutter = (digits + 2).min(inner.width.saturating_sub(1));
    screen.editor_text = Rect::new(
        inner.x + gutter,
        inner.y.saturating_add(1),
        inner.width.saturating_sub(gutter),
        inner.height.saturating_sub(1),
    );
    let text_area = screen.editor_text;
    let height = usize::from(text_area.height);
    let width = usize::from(text_area.width);
    tab.prepare_view(height, width);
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
        let background = if active_row { PANE } else { BACKGROUND };
        let number_area = Rect::new(inner.x, text_area.y + index as u16, gutter, 1);
        let number = format!("{:>width$}  ", row_index + 1, width = usize::from(digits));
        label(
            frame,
            number_area,
            &number,
            style(if active_row { ACCENT } else { MUTED }, background),
        );
        TextLine {
            text: line,
            start,
            has_ending: row_index + 1 < total,
            selection: selection.as_ref(),
            syntax: syntax.map_or(&[], |syntax| syntax.line(row_index)),
            left: tab.left,
            background,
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

fn draw_tabs(frame: &mut Frame<'_>, app: &App, area: Rect, screen: &mut Screen) {
    frame.render_widget(Block::default().style(style(TEXT, BAR)), area);
    let Some(active) = app.active.filter(|_| area.width > 0 && area.height > 0) else {
        return;
    };
    let labels: Vec<_> = app
        .tabs
        .iter()
        .map(|tab| {
            let marker = match (tab.document.disk_conflict, tab.document.is_dirty()) {
                (true, true) => "!*",
                (true, false) => "! ",
                (false, true) => "* ",
                (false, false) => "  ",
            };
            format!("{marker}{} ", file_name(&tab.document.path))
        })
        .collect();
    let widths: Vec<_> = labels
        .iter()
        .map(|text| {
            display_width(text)
                .clamp(6, 26)
                .min(usize::from(area.width)) as u16
        })
        .collect();

    // Fit earlier tabs around the active one without hiding it on narrow screens.
    let mut start = active;
    let mut used = widths[active];
    while start > 0 && widths[start - 1] <= area.width - used {
        start -= 1;
        used += widths[start];
    }
    let mut x = area.x;
    for index in start..app.tabs.len() {
        let available = area.right().saturating_sub(x);
        if available == 0 {
            break;
        }
        let width = widths[index].min(available);
        let tab = Rect::new(x, area.y, width, 1);
        let tab_style = if index == active {
            style(BACKGROUND, ACCENT).add_modifier(Modifier::BOLD)
        } else {
            style(TEXT, BAR)
        };
        label(frame, tab, &labels[index], tab_style);
        screen.tabs.push((index, tab));
        x += width;
    }
}

fn draw_status(frame: &mut Frame<'_>, app: &App, area: Rect) {
    frame.render_widget(Block::default().style(style(TEXT, BAR)), area);
    let language = app.language();
    let detail = app.active_tab().map_or_else(
        || language.text("status-idle-hint").into_owned(),
        |tab| {
            let (row, column) = tab.document.buffer.position();
            let position = Message::new("status-position")
                .with("row", row + 1)
                .with("column", column + 1)
                .render(language);
            if tab.document.disk_conflict {
                format!("{}  |  {position}", language.text("status-disk-changed"))
            } else {
                position.into_owned()
            }
        },
    );
    let width = (display_width(&detail) + 2).min(usize::from(area.width / 2)) as u16;
    let [message, position] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(width)]).areas(area);
    label(
        frame,
        message,
        &format!(" {}", app.status.render(language)),
        style(TEXT, BAR),
    );
    label(
        frame,
        position,
        &format!(" {detail} "),
        style(
            if app
                .active_tab()
                .is_some_and(|tab| tab.document.disk_conflict)
            {
                WARNING
            } else {
                ACCENT
            },
            BAR,
        ),
    );
}

fn draw_menu(frame: &mut Frame<'_>, selected: usize, language: Language, screen: &mut Screen) {
    let bounds = frame.area();
    let menu = Rect::new(
        bounds.x,
        bounds.y.saturating_add(1),
        bounds.width.min(42),
        bounds
            .height
            .saturating_sub(1)
            .min(Command::MENU.len() as u16 + 2),
    );
    frame.render_widget(Clear, menu);
    let title = format!(" {} ", language.text("menu-file"));
    let block = pane(&title, true, PANE);
    let inner = block.inner(menu);
    frame.render_widget(block, menu);
    let height = usize::from(inner.height);
    let start = (selected + 1).saturating_sub(height);
    for (index, (command, title, shortcut)) in
        Command::MENU.iter().enumerate().skip(start).take(height)
    {
        let menu_row = row(inner, (index - start) as u16);
        let menu_style = if selected == index {
            style(BACKGROUND, ACCENT)
        } else {
            style(TEXT, PANE)
        };
        let title = language.text(title);
        let suffix = if matches!(command, Command::OpenFolder | Command::OpenFile) {
            "..."
        } else {
            ""
        };
        let label_text = format!(" {title}{suffix}");
        let padding = 23_usize.saturating_sub(display_width(&label_text)).max(1);
        label(
            frame,
            menu_row,
            &format!("{label_text}{:padding$}{shortcut}", ""),
            menu_style,
        );
        screen.menu_rows.push((*command, menu_row));
    }
}

fn dialog(frame: &mut Frame<'_>, bounds: Rect, title: &str) -> Rect {
    let width = bounds.width.min(62);
    let height = bounds.height.min(7);
    let area = Rect::new(
        bounds.x + (bounds.width - width) / 2,
        bounds.y + (bounds.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, area);
    let title = format!(" {title} ");
    let block = pane(&title, true, PANE);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

fn buttons(frame: &mut Frame<'_>, area: Rect, accept: &str, cancel: &str, screen: &mut Screen) {
    let accept = format!(" {accept} ");
    let cancel = format!(" {cancel} ");
    let [accept_area, cancel_area, _] = Layout::horizontal([
        Constraint::Length(display_width(&accept) as u16),
        Constraint::Length(display_width(&cancel) as u16),
        Constraint::Min(0),
    ])
    .areas(area);
    screen.accept = accept_area;
    screen.cancel = cancel_area;
    label(frame, accept_area, &accept, style(BACKGROUND, ACCENT));
    label(frame, cancel_area, &cancel, style(TEXT, BAR));
}

fn pane(title: &str, focused: bool, background: Color) -> Block<'_> {
    Block::bordered()
        .title(title)
        .border_style(Style::new().fg(if focused { ACCENT } else { BORDER }))
        .style(style(TEXT, background))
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
