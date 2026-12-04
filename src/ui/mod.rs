//! Renders the workbench and returns the hit targets for the current frame.
//! Layout and input share the same rectangles, including when terminals are
//! resized or the explorer, tab strip, and editor are scrolled.

mod comparison;
mod consoles;
mod general;
mod line_markers;
mod markdown;
mod menus;
mod scrollbar;
mod shortcuts;
mod source_control;
mod status;
mod tabs;
mod text;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Paragraph},
};

use crate::{
    app::{
        App, Command, ConsoleAction, DiscardAction, EditorSide, Entry, Focus, GeneralField,
        GitAction, GitDecoration, Menu, MenuItem, OPEN_FOLDER_ICON, Overlay, file_name, reveal,
    },
    editor::text::{
        clip_line, display_width, display_width_from, leading_indent, visible_graphemes,
    },
    i18n::{Language, Message},
    settings::BorderColor,
};
pub(crate) use markdown::MarkdownPreview;
pub(crate) use scrollbar::{Axis, ScrollTarget};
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
const TREE_GUIDE: Color = Color::Rgb(79, 85, 95);
const INDENT_GUIDE: Color = Color::Rgb(68, 73, 82);
const ACTIVE_INDENT_GUIDE: Color = Color::Rgb(101, 109, 122);
const SCROLL_THUMB: Color = Color::Rgb(130, 130, 130);
const SCROLL_TRACK: Color = Color::Rgb(74, 74, 74);
const MIN_EXPLORER_WIDTH: u16 = 10;
const MIN_EDITOR_WIDTH: u16 = 16;
pub(crate) const MIN_SPLIT_EDITOR_WIDTH: u16 = 12;
const EDITOR_TOOLBAR_BUTTON_WIDTH: u16 = 3;
/// Minimum terminal width, in cells, for each side of a split session.
pub(crate) const MIN_CONSOLE_GRID_WIDTH: u16 = 5;

/// The visible targets for mouse input; hidden targets have empty rectangles.
#[derive(Default)]
pub(crate) struct Screen {
    pub(crate) topbar: Rect,
    pub(crate) menu_buttons: Vec<(Menu, Rect)>,
    pub(crate) explorer: Rect,
    pub(crate) explorer_rows: Rect,
    pub(crate) explorer_scroll: ScrollTarget,
    pub(crate) explorer_horizontal: ScrollTarget,
    pub(crate) explorer_left_limit: usize,
    pub(crate) editor: Rect,
    pub(crate) editor_views: Vec<EditorViewTarget>,
    pub(crate) editor_text: Rect,
    editor_caret: Option<Position>,
    pub(crate) editor_scroll: ScrollTarget,
    pub(crate) editor_horizontal: ScrollTarget,
    pub(crate) editor_left_limit: usize,
    pub(crate) editor_split_button: Rect,
    pub(crate) comparison_close: Rect,
    pub(crate) markdown_preview_button: Rect,
    pub(crate) markdown_side_button: Rect,
    pub(crate) editor_split_divider: Rect,
    pub(crate) pane_divider: Rect,
    pub(crate) resize_pointer: bool,
    pub(crate) tabs: Vec<TabTarget>,
    pub(crate) menu_rows: Vec<(MenuItem, Rect)>,
    pub(crate) general_fields: Vec<GeneralTarget>,
    pub(crate) shortcut_rows: Rect,
    pub(crate) shortcut_scroll: ScrollTarget,
    pub(crate) path_input: Rect,
    pub(crate) accept: Rect,
    pub(crate) browse: Rect,
    pub(crate) cancel: Rect,
    pub(crate) wrap_toggle: Rect,
    pub(crate) terminal_panel: Rect,
    pub(crate) console_grid_divider: Rect,
    pub(crate) console_split_divider: Rect,
    pub(crate) console_list_divider: Rect,
    pub(crate) console_buttons: Vec<(ConsoleAction, Rect)>,
    pub(crate) console_grids: Vec<ConsoleGridTarget>,
    pub(crate) console_list: Rect,
    pub(crate) git_panel: Rect,
    pub(crate) git_divider: Rect,
    pub(crate) git_buttons: Vec<(GitAction, Rect)>,
    pub(crate) git_input: Rect,
    pub(crate) git_list: Rect,
    pub(crate) git_scroll: ScrollTarget,
    pub(crate) git_choices: Vec<(usize, Rect)>,
}

/// A vertically resizable panel and its enclosing column.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Panel {
    Terminal,
    Git,
}

/// A rendered tab and its separate close button, if visible.
pub(crate) struct TabTarget {
    pub(crate) index: usize,
    pub(crate) area: Rect,
    pub(crate) close: Rect,
}

/// The bounds and scrollbar of one rendered terminal session.
pub(crate) struct ConsoleGridTarget {
    pub(crate) index: usize,
    pub(crate) area: Rect,
    pub(crate) scroll: ScrollTarget,
}

/// The hit targets and scroll ranges for one visible editor group.
#[derive(Clone, Copy, Default)]
pub(crate) struct EditorViewTarget {
    pub(crate) side: EditorSide,
    pub(crate) area: Rect,
    pub(crate) text: Rect,
    pub(crate) scroll: ScrollTarget,
    pub(crate) horizontal: ScrollTarget,
    pub(crate) left_limit: usize,
    /// Last vertical origin for a read-only view; absent in an editable view.
    pub(crate) preview_last: Option<usize>,
}

/// The regions that focus and change an editable General setting.
pub(crate) struct GeneralTarget {
    pub(crate) field: GeneralField,
    pub(crate) area: Rect,
    pub(crate) previous: Rect,
    pub(crate) next: Rect,
}

impl Screen {
    pub(crate) fn editor_view(&self, side: EditorSide) -> Option<&EditorViewTarget> {
        self.editor_views.iter().find(|view| view.side == side)
    }

    pub(crate) fn editor_view_at(&self, point: Position) -> Option<&EditorViewTarget> {
        self.editor_views
            .iter()
            .find(|view| view.area.contains(point))
    }

    pub(crate) fn tab_at(&self, point: Position) -> Option<&TabTarget> {
        self.tabs.iter().find(|tab| tab.area.contains(point))
    }

    pub(crate) fn console_at(&self, point: Position) -> Option<&ConsoleGridTarget> {
        self.console_grids
            .iter()
            .find(|grid| grid.area.contains(point))
    }

    pub(crate) fn panel_divider_at(&self, point: Position) -> Option<(Panel, u16, u16)> {
        [
            (
                Panel::Terminal,
                self.console_grid_divider,
                self.terminal_panel,
            ),
            (Panel::Git, self.git_divider, self.git_panel),
        ]
        .into_iter()
        .find_map(|(panel, divider, area)| {
            divider
                .contains(point)
                .then_some((panel, area.bottom(), area.y))
        })
    }
}

/// Draws the workbench, then layers the current menu or dialog above it.
///
/// Set `show_divider_hint` when the terminal cannot show a native resize pointer.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App, show_divider_hint: bool) -> Screen {
    let bounds = frame.area();
    let language = app.language();
    let border = border_color(app.settings.preferences.border_color);
    frame.render_widget(Block::default().style(TERMINAL_STYLE), bounds);
    let topbar_height = if bounds.height >= 5 { 3 } else { 1 };
    let [topbar, workbench, footer] = Layout::vertical([
        Constraint::Length(topbar_height),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(bounds);
    let default_explorer_width = if workbench.width >= 54 {
        (workbench.width / 4).clamp(20, 36)
    } else {
        workbench.width / 3
    };
    let resizable = workbench.width >= MIN_EXPLORER_WIDTH + MIN_EDITOR_WIDTH + 2;
    let explorer_width = if resizable {
        let width = app.explorer_width.unwrap_or(default_explorer_width);
        clamp_explorer_width(i32::from(width), workbench.width)
    } else {
        default_explorer_width
    };
    let [explorer, editor] =
        Layout::horizontal([Constraint::Length(explorer_width), Constraint::Min(0)])
            .areas(workbench);
    let (explorer, git_panel) =
        split_panel(explorer, app.git.visible, app.git.expanded, app.git.height);
    let (editor, terminal_panel) =
        split_panel(editor, app.consoles.visible, false, app.consoles.height);
    let mut screen = Screen {
        explorer,
        editor,
        pane_divider: if resizable {
            Rect::new(editor.x - 1, workbench.y, 2, workbench.height)
        } else {
            Rect::ZERO
        },
        terminal_panel,
        console_grid_divider: panel_divider(editor, terminal_panel),
        git_panel,
        git_divider: if app.git.expanded {
            Rect::ZERO
        } else {
            panel_divider(explorer, git_panel)
        },
        ..Screen::default()
    };

    menus::bar(frame, topbar, language, &app.overlay, border, &mut screen);
    draw_explorer(frame, app, &mut screen);
    draw_editor(frame, app, &mut screen);
    consoles::draw(frame, app, &mut screen);
    source_control::draw(frame, app, &mut screen);
    if let Some(point) = app.divider_pointer(screen.pane_divider) {
        screen.resize_pointer = true;
        let highlight = Style::new()
            .fg(border)
            .add_modifier(Modifier::BOLD)
            .remove_modifier(Modifier::DIM);
        // Emphasize the shared edge without adding another column to either panel.
        for y in workbench.y + 1..workbench.bottom().saturating_sub(1) {
            for x in screen.pane_divider.left()..screen.pane_divider.right() {
                frame.buffer_mut()[(x, y)].set_style(highlight);
            }
        }
        if show_divider_hint {
            // Windows Terminal does not support changing the native pointer via OSC 22.
            frame.buffer_mut()[(point.x, point.y)]
                .set_symbol("↔")
                .set_style(highlight);
        }
    }
    if let Some(point) = app.divider_pointer(screen.editor_split_divider) {
        screen.resize_pointer = true;
        let highlight = Style::new()
            .fg(border)
            .add_modifier(Modifier::BOLD)
            .remove_modifier(Modifier::DIM);
        for y in screen.editor_split_divider.top()..screen.editor_split_divider.bottom() {
            frame.buffer_mut()[(point.x, y)].set_style(highlight);
        }
        if show_divider_hint {
            frame.buffer_mut()[(point.x, point.y)]
                .set_symbol("↔")
                .set_style(highlight);
        }
    }
    if let Some(point) = app.divider_pointer(screen.console_split_divider) {
        screen.resize_pointer = true;
        let highlight = Style::new()
            .fg(border)
            .add_modifier(Modifier::BOLD)
            .remove_modifier(Modifier::DIM);
        for y in screen.console_split_divider.top()..screen.console_split_divider.bottom() {
            frame.buffer_mut()[(point.x, y)].set_style(highlight);
        }
        if show_divider_hint {
            frame.buffer_mut()[(point.x, point.y)]
                .set_symbol("↔")
                .set_style(highlight);
        }
    }
    if matches!(app.overlay, Overlay::None)
        && let Some(point) = app.pointer
        && let Some((panel, _, _)) = screen.panel_divider_at(point)
    {
        let divider = match panel {
            Panel::Terminal => screen.console_grid_divider,
            Panel::Git => screen.git_divider,
        };
        let highlight = Style::new()
            .fg(border)
            .add_modifier(Modifier::BOLD)
            .remove_modifier(Modifier::DIM);
        for x in divider.left().saturating_add(1)..divider.right().saturating_sub(1) {
            let cell = &mut frame.buffer_mut()[(x, point.y)];
            // Keep the title readable when the pointer is on the divider.
            if cell.symbol() == "─" {
                cell.set_style(highlight);
                if x == point.x {
                    cell.set_symbol("↕");
                }
            }
        }
    }
    status::draw(frame, app, footer);
    draw_completion(frame, app, &screen);

    match &mut app.overlay {
        Overlay::Menu { menu, selected } => {
            menus::dropdown(frame, *menu, *selected, language, border, &mut screen)
        }
        Overlay::General(general) => general::draw(frame, language, general, &mut screen),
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
                    &mut screen,
                );
            }
        }
        Overlay::Shortcuts { top } => shortcuts::draw(frame, language, border, top, &mut screen),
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
                &mut screen,
            );
        }
        Overlay::Git(git) => source_control::draw_dialog(frame, git, language, border, &mut screen),
        Overlay::None => {}
    }
    screen
}

/// Covers both adjacent borders between vertically stacked panels.
fn panel_divider(upper: Rect, lower: Rect) -> Rect {
    if upper.is_empty() || lower.is_empty() {
        return Rect::ZERO;
    }
    Rect::new(lower.x, lower.y.saturating_sub(1), lower.width, 2)
}

/// Keeps enough rows for both panes unless the user expands the lower one.
fn split_panel(area: Rect, visible: bool, expanded: bool, requested: Option<u16>) -> (Rect, Rect) {
    if !visible || area.is_empty() {
        return (area, Rect::ZERO);
    }
    let height = if expanded {
        area.height
    } else {
        let max = area.height.saturating_sub(3);
        requested.unwrap_or(area.height / 2).clamp(max.min(5), max)
    };
    let upper = Rect {
        height: area.height - height,
        ..area
    };
    let lower = Rect {
        y: upper.bottom(),
        height,
        ..area
    };
    (upper, lower)
}

fn buttons_in_row<A: Copy>(
    frame: &mut Frame<'_>,
    area: Rect,
    items: impl IntoIterator<Item = (A, impl AsRef<str>)>,
    targets: &mut Vec<(A, Rect)>,
) {
    let mut x = area.x;
    for (action, title) in items {
        let title = title.as_ref();
        let width = (display_width(title) as u16).min(area.right() - x);
        if width == 0 || area.height == 0 {
            break;
        }
        let button = Rect::new(x, area.y, width, 1);
        label(frame, button, title, style(TEXT, BAR));
        targets.push((action, button));
        x += width;
    }
}

/// Constrains an explorer resize while leaving room for both panes.
pub(crate) fn clamp_explorer_width(width: i32, workbench_width: u16) -> u16 {
    width.clamp(
        i32::from(MIN_EXPLORER_WIDTH),
        i32::from(
            workbench_width
                .saturating_sub(MIN_EDITOR_WIDTH)
                .max(MIN_EXPLORER_WIDTH),
        ),
    ) as u16
}

fn draw_explorer(frame: &mut Frame<'_>, app: &mut App, screen: &mut Screen) {
    let focused = app.focus == Focus::Explorer;
    let show_scrollbars = app.show_scrollbars(Focus::Explorer, screen.explorer);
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

    let title = format!(" {OPEN_FOLDER_ICON}{}", file_name(&explorer.root));
    let title_area = row(inner, 0);
    let folder_icon_color = border_color(app.settings.preferences.border_color);
    label(
        frame,
        title_area,
        &title,
        TERMINAL_STYLE.add_modifier(Modifier::BOLD),
    );
    if title_area.width >= 2 && title_area.height > 0 {
        frame.buffer_mut()[(title_area.x + 1, title_area.y)].set_fg(folder_icon_color);
    }
    let rows = screen.explorer_rows;
    let vertical_space = if rows.width >= 4 { 2 } else { 0 };
    screen.explorer_rows.width -= vertical_space;
    let width = usize::from(screen.explorer_rows.width);
    let left_limit = explorer.content_width.saturating_sub(width);
    let has_horizontal = left_limit > 0 && rows.height >= 2 && width >= 2;
    screen.explorer_left_limit = left_limit;
    screen.explorer_rows.height -= u16::from(has_horizontal);
    explorer.left = explorer.left.min(left_limit);
    let area = screen.explorer_rows;
    let height = usize::from(area.height);
    explorer.prepare_view(height);
    let last = explorer.rows.len().saturating_sub(height.max(1));
    if show_scrollbars && last > 0 && height >= 2 && vertical_space > 0 {
        screen.explorer_scroll = pane_scrollbar(
            frame,
            Rect::new(area.right(), area.y, 1, area.height),
            Axis::Vertical,
            explorer.top,
            last,
        );
    }
    if show_scrollbars && has_horizontal {
        screen.explorer_horizontal = pane_scrollbar(
            frame,
            Rect::new(area.x, area.bottom(), area.width, 1),
            Axis::Horizontal,
            explorer.left,
            left_limit,
        );
    }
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
        let selected = focused && explorer.top + line == explorer.selected;
        let row = row(area, line as u16);
        let decoration = app.git.decoration(&entry.path);
        draw_explorer_entry(
            frame,
            row,
            entry,
            explorer.left,
            selected,
            decoration,
            folder_icon_color,
        );
        // Keep the status visible even when the file name scrolls out of view.
        if vertical_space > 0
            && let Some(change) = decoration
        {
            let foreground = git_decoration_color(change);
            let badge = if entry.directory {
                "•"
            } else {
                change.badge()
            };
            label(
                frame,
                Rect::new(rows.right() - 1, row.y, 1, 1),
                badge,
                TERMINAL_STYLE
                    .fg(foreground)
                    .bg(if selected { BAR } else { Color::Reset }),
            );
        }
    }
}

/// Renders clipped tree segments separately so guides, icons, and Git colors stay distinct.
fn draw_explorer_entry(
    frame: &mut Frame<'_>,
    area: Rect,
    entry: &Entry,
    left: usize,
    selected: bool,
    decoration: Option<GitDecoration>,
    folder_icon_color: Color,
) {
    let background = if selected { BAR } else { Color::Reset };
    let base = TERMINAL_STYLE.bg(background);
    let name_color = decoration.map_or(
        if selected { TEXT } else { Color::Reset },
        git_decoration_color,
    );
    let name_style = base.fg(name_color).add_modifier(if entry.directory {
        Modifier::BOLD
    } else {
        Modifier::empty()
    });
    let tree_style = base.fg(if selected { MUTED } else { TREE_GUIDE });
    let marker_style = base.fg(MUTED);
    let icon_style = base.fg(folder_icon_color);
    let prefix = entry.tree_prefix();
    let (chevron, icon) = entry.markers();
    let name = file_name(&entry.path);
    let mut column = 0_usize;
    let width = usize::from(area.width);
    let mut spans = Vec::with_capacity(4);
    for (text, text_style) in [
        (prefix.as_str(), tree_style),
        (chevron, marker_style),
        (icon, icon_style),
        (name.as_ref(), name_style),
    ] {
        if column >= left.saturating_add(width) {
            break;
        }
        let clipped: String = visible_graphemes(text, column, left, width)
            .map(|(_, symbol)| symbol)
            .collect();
        if !clipped.is_empty() {
            spans.push(Span::styled(clipped, text_style));
        }
        column += display_width_from(text, column);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)).style(base), area);
}

/// Maps an explorer Git status to its change color.
fn git_decoration_color(change: GitDecoration) -> Color {
    match change {
        GitDecoration::Untracked | GitDecoration::Added => Color::Rgb(115, 201, 145),
        GitDecoration::Modified => WARNING,
        GitDecoration::Conflict => Color::Rgb(241, 130, 130),
    }
}

fn draw_editor(frame: &mut Frame<'_>, app: &mut App, screen: &mut Screen) {
    let focused = app.focus == Focus::Editor;
    let wrap = app.settings.preferences.wrap_lines;
    let language = app.language();
    let title = format!(" {} ", language.text("editor-title"));
    let border = workbench_border(app.settings.preferences.border_color, focused);
    let block = pane(&title, border, TERMINAL_STYLE);
    let inner = block.inner(screen.editor);
    frame.render_widget(block, screen.editor);
    if let Some(comparison) = &mut app.git.comparison {
        comparison::draw(frame, comparison, inner, language, border, screen);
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
        draw_editor_view(frame, app, EditorSide::Primary, primary, wrap, screen);
        draw_editor_view(frame, app, EditorSide::Secondary, secondary, wrap, screen);
    } else {
        let side = if app.split_active.is_some() {
            app.editor_side
        } else {
            EditorSide::Primary
        };
        draw_editor_view(frame, app, side, body, wrap, screen);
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
    frame: &mut Frame<'_>,
    tabs: &mut Rect,
    pointer: Option<Position>,
    text: &str,
    width: u16,
) -> Rect {
    tabs.width -= width;
    let target = Rect::new(tabs.right(), tabs.y, width, tabs.height);
    let color = if pointer.is_some_and(|point| target.contains(point)) {
        style(INK, MUTED)
    } else {
        style(TEXT, BAR)
    };
    label(frame, target, text, color);
    target
}

fn draw_editor_view(
    frame: &mut Frame<'_>,
    app: &mut App,
    side: EditorSide,
    area: Rect,
    wrap: bool,
    screen: &mut Screen,
) {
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
                TERMINAL_STYLE,
            );
        }
        if area.height > 1 {
            label(
                frame,
                row(area, 1),
                &app.language().text("editor-open-hint"),
                TERMINAL_STYLE.add_modifier(Modifier::DIM),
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
    let marker_color = border_color(app.settings.preferences.border_color);
    if let Some((preview, buffer)) = app.markdown_preview(side) {
        preview.draw(frame, buffer, &mut target, language, focused);
        screen.editor_views.push(target);
        return;
    }
    let slot = app.editor_view_slot(side);
    let Some(tab) = app.tabs.get_mut(index) else {
        screen.editor_views.push(target);
        return;
    };

    let buffer = &tab.document.buffer;
    let changes = tab.line_markers.changes(buffer.revision());
    let view = &mut tab.views[slot];
    let total = buffer.line_count();
    let digits = total.ilog10() as u16 + 1;
    let gutter = (digits + 2).min(area.width.saturating_sub(1));
    let available = area.width.saturating_sub(gutter);
    // The space stays reserved while the bars are hidden so text doesn't reflow on hover.
    let vertical_space = if available >= 3 { 2 } else { 0 };
    let text_width = available - vertical_space;
    let width = usize::from(text_width);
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
    view.prepare_view(buffer, height, width);
    let end = view.top.saturating_add(height).min(view.viewport.row_count);
    // Show a source view only once every visible line has its initial colors.
    if end > view.top && !tab.syntax.covers(view.viewport.row(end - 1).line) {
        label(
            frame,
            row(area, 0),
            &language.text("editor-loading"),
            TERMINAL_STYLE.fg(MUTED),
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
        line_markers::draw_track(
            frame,
            track,
            target.scroll.thumb,
            &view.viewport,
            changes,
            marker_color,
        );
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
        if visual.start == 0 {
            let number_style = TERMINAL_STYLE.add_modifier(if active_row {
                Modifier::BOLD
            } else {
                Modifier::DIM
            });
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
                marker_color,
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
            base: TERMINAL_STYLE,
        }
        .draw(frame, area);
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
    frame: &mut Frame<'_>,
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
        ACTIVE_INDENT_GUIDE
    } else {
        INDENT_GUIDE
    };
    for column in (first..end).step_by(indent_width) {
        frame.buffer_mut()[(area.x + (column - left) as u16, area.y)]
            .set_symbol("│")
            .set_fg(color);
    }
}

fn draw_completion(frame: &mut Frame<'_>, app: &App, screen: &Screen) {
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
            style(INK, ACCENT)
        } else {
            style(TEXT, BAR)
        };
        label(
            frame,
            row(area, offset as u16),
            &format!(" {}", item.label()),
            colors,
        );
    }
}

fn pane_scrollbar(
    frame: &mut Frame<'_>,
    area: Rect,
    axis: Axis,
    origin: usize,
    last: usize,
) -> ScrollTarget {
    scrollbar::draw(
        frame,
        area,
        axis,
        origin,
        last,
        TERMINAL_STYLE.fg(SCROLL_THUMB),
        TERMINAL_STYLE.fg(SCROLL_TRACK),
    )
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
