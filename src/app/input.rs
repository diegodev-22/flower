//! Translates terminal input into workspace actions and text edits.
//!
//! Mouse hit targets come from the last rendered frame, so they use the
//! same geometry as the controls shown to the user.

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Position;

use super::{
    App, Command, ConsoleAction, DiscardAction, EditorSide, Focus, GitAction, GitDialog, Menu,
    Overlay, clipboard::ClipboardAction, shortcut_count,
};
use crate::{
    editor::text::{Indentation, Movement, TextBuffer},
    i18n::Message,
    ui::Screen,
};

impl App {
    /// Handles input and returns whether the workbench needs to be redrawn.
    pub(crate) fn handle(&mut self, event: Event, screen: &Screen) -> bool {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                self.scroll_drag = None;
                self.selecting_text = false;
                self.pointer = None;
                self.key(key, screen);
            }
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::Moved => {
                let point = Position::new(mouse.column, mouse.row);
                let hover_target = |point| {
                    (
                        screen
                            .tab_at(point)
                            .map(|tab| (tab.index, tab.close.contains(point))),
                        screen.editor_split_button.contains(point),
                        screen.markdown_preview_button.contains(point),
                        screen.markdown_side_button.contains(point),
                    )
                };
                let previous = self.pointer.map(hover_target);
                let panes = |point| {
                    (
                        screen.explorer.contains(point),
                        screen.editor.contains(point),
                        screen.pane_divider.contains(point).then_some(point),
                        screen
                            .panel_divider_at(point)
                            .map(|(panel, _, _)| (panel, point)),
                        screen
                            .console_split_divider
                            .contains(point)
                            .then_some(point),
                        screen.editor_view_at(point).map(|view| view.side),
                        screen.editor_split_divider.contains(point).then_some(point),
                    )
                };
                let previous_panes = self.pointer.map(panes).unwrap_or_default();
                self.pointer = Some(point);
                return previous != Some(hover_target(point)) || previous_panes != panes(point);
            }
            Event::Mouse(mouse) => self.mouse(mouse, screen),
            Event::Paste(text) => {
                self.dismiss_completion();
                self.paste(&text);
            }
            Event::Resize(..) => {
                self.scroll_drag = None;
                self.selecting_text = false;
                self.reveal_editor_cursors();
                if let Some(explorer) = &mut self.explorer {
                    explorer.reveal_selection = true;
                }
            }
            Event::FocusGained => self.refresh(),
            Event::FocusLost => {
                self.dismiss_completion();
                self.pointer = None;
                self.scroll_drag = None;
                self.selecting_text = false;
            }
            _ => return false,
        }
        true
    }

    fn key(&mut self, key: KeyEvent, screen: &Screen) {
        if self.completion_key(key) {
            return;
        }
        if matches!(self.overlay, Overlay::None) {
            if key.code == KeyCode::Char('`') && key.modifiers == KeyModifiers::CONTROL {
                self.console_action(ConsoleAction::Toggle);
                return;
            }
            if self.focus == Focus::Terminal
                && shortcut(key) != Some(Command::Quit)
                && !(key.modifiers.is_empty() && matches!(key.code, KeyCode::F(6 | 10)))
            {
                let result = if matches!(key.code, KeyCode::Char('v' | 'V'))
                    && key.modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT
                {
                    self.clipboard
                        .read()
                        .map_err(std::io::Error::other)
                        .and_then(|text| {
                            self.consoles
                                .active_mut()
                                .map_or(Ok(()), |console| console.paste(&text))
                        })
                } else {
                    self.consoles
                        .active_mut()
                        .map_or(Ok(()), |console| console.key(key))
                };
                if let Err(error) = result {
                    self.set_status(Some(Message::error("terminal-error", error)));
                }
                return;
            }
        }
        if let Some(action) = clipboard_shortcut(key) {
            self.clipboard_action(action);
            return;
        }
        if !matches!(self.overlay, Overlay::None) {
            self.overlay_key(key, screen);
            return;
        }
        if let Some(command) = shortcut(key) {
            self.command(command);
            return;
        }
        match key.code {
            KeyCode::F(5) if key.modifiers.is_empty() => {
                self.refresh();
                self.refresh_source_control(true);
            }
            KeyCode::F(6) if key.modifiers.is_empty() => {
                self.focus = match self.focus {
                    Focus::Explorer => {
                        if self.git.comparison.is_none() && screen.editor_views.len() == 2 {
                            self.focus_editor_side(EditorSide::Primary);
                        }
                        Focus::Editor
                    }
                    Focus::Editor
                        if self.git.comparison.is_none()
                            && self.editor_side == EditorSide::Primary
                            && screen.editor_views.len() == 2 =>
                    {
                        self.focus_editor_side(EditorSide::Secondary);
                        Focus::Editor
                    }
                    Focus::Editor if self.consoles.visible => Focus::Terminal,
                    Focus::Editor | Focus::Terminal if self.git.visible => Focus::Git,
                    _ => Focus::Explorer,
                };
            }
            KeyCode::F(7) if key.modifiers.is_empty() => self.cycle_tab(false),
            KeyCode::F(8) if key.modifiers.is_empty() => self.cycle_tab(true),
            KeyCode::F(10) if key.modifiers.is_empty() => self.toggle_menu(Menu::File),
            _ if self.focus == Focus::Editor => self.editor_key(key, screen),
            _ if self.focus == Focus::Git => self.git_key(key, screen),
            _ if self.focus == Focus::Explorer && key.modifiers.is_empty() => {
                self.explorer_key(key.code, screen)
            }
            _ => {}
        }
    }

    fn overlay_key(&mut self, key: KeyEvent, screen: &Screen) {
        if key.code == KeyCode::Esc {
            self.cancel_overlay();
            return;
        }
        let yes = self.language().yes_key();
        match &mut self.overlay {
            Overlay::Menu { menu, selected } if key.modifiers.is_empty() => match key.code {
                KeyCode::Down => *selected = (*selected + 1) % menu.items().len(),
                KeyCode::Up => {
                    *selected = (*selected + menu.items().len() - 1) % menu.items().len()
                }
                KeyCode::Left | KeyCode::Right => {
                    *menu = menu.adjacent(key.code == KeyCode::Right);
                    *selected = 0;
                }
                KeyCode::Enter => {
                    let item = menu.items()[*selected];
                    self.choose_menu_item(item);
                }
                KeyCode::F(10) => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::General(general) if key.modifiers.is_empty() => match key.code {
                KeyCode::Up => general.switch_field(false),
                KeyCode::Down | KeyCode::Tab => general.switch_field(true),
                KeyCode::Left => general.step(false),
                KeyCode::Right => general.step(true),
                KeyCode::Enter => {
                    let preferences = general.preferences;
                    self.apply_preferences(preferences);
                }
                _ => {}
            },
            Overlay::General(general)
                if key.code == KeyCode::BackTab && key.modifiers == KeyModifiers::SHIFT =>
            {
                general.switch_field(false);
            }
            Overlay::Editing { wrap_lines } if key.modifiers.is_empty() => match key.code {
                KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right => *wrap_lines = !*wrap_lines,
                KeyCode::Enter => {
                    let wrap_lines = *wrap_lines;
                    self.apply_editing(wrap_lines);
                }
                _ => {}
            },
            Overlay::Shortcuts { top } if key.modifiers.is_empty() => {
                let page = usize::from(screen.shortcut_rows.height).max(1);
                let last = shortcut_count().saturating_sub(page);
                *top = match key.code {
                    KeyCode::Up => top.saturating_sub(1),
                    KeyCode::Down => top.saturating_add(1),
                    KeyCode::PageUp => top.saturating_sub(page),
                    KeyCode::PageDown => top.saturating_add(page),
                    KeyCode::Home => 0,
                    KeyCode::End => last,
                    KeyCode::Enter => {
                        self.overlay = Overlay::None;
                        return;
                    }
                    _ => *top,
                }
                .min(last);
            }
            Overlay::OpenPath {
                browse_requested, ..
            } if matches!(key.code, KeyCode::Char('b' | 'B'))
                && key.modifiers == KeyModifiers::CONTROL =>
            {
                *browse_requested = true;
            }
            Overlay::OpenPath { input, .. } => match key.code {
                KeyCode::Enter if key.modifiers.is_empty() => self.submit_path(),
                _ => edit_text(input, key, None),
            },
            Overlay::Git(dialog) => {
                if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                    self.submit_git_dialog();
                    return;
                }
                match dialog.as_mut() {
                    GitDialog::GithubSetup { .. } => {}
                    GitDialog::Branch { input, .. } => edit_text(input, key, None),
                    GitDialog::Choices {
                        selected, items, ..
                    } => {
                        *selected = scroll_index(*selected, key.code, screen.git_list.height)
                            .min(items.len().saturating_sub(1));
                    }
                    GitDialog::Output {
                        text, top, left, ..
                    } => {
                        *top = scroll_index(*top, key.code, screen.git_list.height).min(
                            text.lines()
                                .count()
                                .saturating_sub(usize::from(screen.git_list.height)),
                        );
                        match key.code {
                            KeyCode::Left => *left = left.saturating_sub(4),
                            KeyCode::Right => *left = left.saturating_add(4),
                            _ => {}
                        }
                    }
                }
            }
            Overlay::ConfirmDiscard(action) if is_text_input(key.modifiers) => match key.code {
                KeyCode::Char(character)
                    if character.eq_ignore_ascii_case(&yes)
                        || character.eq_ignore_ascii_case(&'y') =>
                {
                    let action = *action;
                    self.discard(action);
                }
                KeyCode::Char('n' | 'N') | KeyCode::Enter => self.cancel_overlay(),
                _ => {}
            },
            _ => {}
        }
    }

    fn git_key(&mut self, key: KeyEvent, screen: &Screen) {
        if self.git.editing_message {
            match key.code {
                KeyCode::Enter if key.modifiers.is_empty() => self.git_action(GitAction::Commit),
                KeyCode::Esc => self.git.editing_message = false,
                _ if !self.git.busy() => edit_text(&mut self.git.message, key, None),
                _ => {}
            }
        } else {
            match key.code {
                KeyCode::Enter => self.git.editing_message = true,
                KeyCode::PageUp | KeyCode::PageDown | KeyCode::Up | KeyCode::Down => {
                    let delta = scroll_index(self.git.top, key.code, screen.git_list.height)
                        as isize
                        - self.git.top as isize;
                    self.git.scroll(delta, screen.git_list.height);
                }
                _ => {}
            }
        }
    }

    fn editor_key(&mut self, key: KeyEvent, screen: &Screen) {
        if let Some(comparison) = &mut self.git.comparison {
            if key.code == KeyCode::Esc {
                self.git.close_comparison();
            } else if let Some(view) = screen.editor_views.first() {
                match key.code {
                    KeyCode::Left => comparison.left = comparison.left.saturating_sub(4),
                    KeyCode::Right => comparison.left = (comparison.left + 4).min(view.left_limit),
                    _ => {
                        comparison.top = scroll_index(comparison.top, key.code, view.text.height)
                            .min(view.preview_last.unwrap_or_default());
                    }
                }
            }
            return;
        }
        let side = self.editor_side;
        if let Some((preview, _)) = self.markdown_preview(side) {
            if let Some(view) = screen.editor_view(side)
                && let Some(last) = view.preview_last
                && (key.modifiers.is_empty()
                    || (key.modifiers == KeyModifiers::CONTROL
                        && matches!(key.code, KeyCode::Home | KeyCode::End)))
            {
                preview.top =
                    scroll_index(preview.top, key.code, view.area.height.saturating_sub(1))
                        .min(last);
            }
            return;
        }
        let slot = self.editor_view_slot(self.editor_side);
        let indentation = match self.active_language() {
            Some(language) if language.server == crate::lsp::Server::Python => Indentation::Python,
            Some(_) => Indentation::Braces,
            None => Indentation::Plain,
        };
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let view = &mut tab.views[slot];
        let page = screen.editor_text.height.max(1) as isize;
        let modifiers = key.modifiers - KeyModifiers::SHIFT;
        let extend = key.modifiers.contains(KeyModifiers::SHIFT);
        if view.viewport.is_wrapped()
            && (modifiers.is_empty() || modifiers == KeyModifiers::CONTROL)
            && let Some(Movement::Rows(rows)) = movement(
                key.code,
                modifiers == KeyModifiers::CONTROL,
                extend,
                Some(page),
            )
        {
            let (line, column) = tab.document.buffer.position();
            let (row, column) = view.viewport.caret(line, column);
            let target = row
                .saturating_add_signed(rows)
                .min(view.viewport.row_count - 1);
            let visual = view.viewport.row(target);
            let buffer = &mut tab.document.buffer;
            let preferred = buffer.visual_column(column);
            buffer.move_to_visual_row(visual.line, visual.column(preferred), preferred, extend);
            view.reveal_cursor = true;
            return;
        }
        let revision = tab.document.buffer.revision();
        let buffer = &mut tab.document.buffer;
        if is_text_input(key.modifiers) {
            match key.code {
                KeyCode::Enter => buffer.insert_newline(indentation),
                KeyCode::Tab => buffer.insert_indent(indentation),
                KeyCode::Backspace if indentation != Indentation::Plain => {
                    buffer.backspace_code();
                }
                KeyCode::Char(character)
                    if !character.is_control() && indentation != Indentation::Plain =>
                {
                    buffer.type_code_character(character, indentation);
                }
                _ => edit_text(buffer, key, Some(page)),
            }
        } else {
            edit_text(buffer, key, Some(page));
        }
        view.reveal_cursor = true;
        if tab.document.buffer.revision() != revision
            && matches!(key.code, KeyCode::Char(_) | KeyCode::Backspace)
        {
            self.schedule_completion();
        }
    }

    fn explorer_key(&mut self, code: KeyCode, screen: &Screen) {
        let Some(explorer) = &mut self.explorer else {
            return;
        };
        let page = screen.explorer_rows.height.max(1) as isize;
        match code {
            KeyCode::Up => explorer.select(explorer.selected.saturating_sub(1)),
            KeyCode::Down => explorer.select(explorer.selected + 1),
            KeyCode::PageUp => explorer.select(explorer.selected.saturating_add_signed(-page)),
            KeyCode::PageDown => explorer.select(explorer.selected.saturating_add_signed(page)),
            KeyCode::Home => explorer.select(0),
            KeyCode::End => explorer.select(explorer.rows.len().saturating_sub(1)),
            KeyCode::Enter => self.open_selected(),
            KeyCode::Right => {
                if let Some(entry) = explorer.selected_entry() {
                    if entry.expanded
                        && explorer
                            .rows
                            .get(explorer.selected + 1)
                            .is_some_and(|row| row.depth > entry.depth)
                    {
                        explorer.select(explorer.selected + 1);
                    } else if entry.directory
                        && !entry.expanded
                        && let Err(error) = explorer.set_expanded(true)
                    {
                        self.set_status(Some(Message::error("status-expand-error", error)));
                    }
                }
            }
            KeyCode::Left => {
                if explorer
                    .selected_entry()
                    .is_some_and(|entry| entry.expanded)
                {
                    if let Err(error) = explorer.set_expanded(false) {
                        self.set_status(Some(Message::error("status-collapse-error", error)));
                    }
                } else {
                    explorer.select_parent();
                }
            }
            _ => {}
        }
    }

    fn open_selected(&mut self) {
        let Some(explorer) = &mut self.explorer else {
            return;
        };
        let Some(entry) = explorer.selected_entry() else {
            return;
        };
        if entry.directory {
            if let Err(error) = explorer.set_expanded(!entry.expanded) {
                self.set_status(Some(Message::error("status-folder-error", error)));
            }
        } else {
            let result = entry
                .path
                .canonicalize()
                .and_then(|path| self.open_file(path));
            if let Err(error) = result {
                self.set_status(Some(Message::error("status-file-error", error)));
            }
        }
    }

    fn submit_path(&mut self) {
        let Overlay::OpenPath { command, input, .. } = &self.overlay else {
            return;
        };
        let (command, text) = (*command, input.as_str().to_owned());
        if self.open_path(command, &text) && matches!(self.overlay, Overlay::OpenPath { .. }) {
            self.overlay = Overlay::None;
        }
    }

    fn toggle_menu(&mut self, target: Menu) {
        self.overlay = if matches!(self.overlay, Overlay::Menu { menu, .. } if menu == target) {
            Overlay::None
        } else {
            Overlay::Menu {
                menu: target,
                selected: 0,
            }
        };
    }

    fn cycle_tab(&mut self, forward: bool) {
        if let Some(index) = self.active_tab_index() {
            let count = self.tabs.len();
            let next = if forward {
                (index + 1) % count
            } else {
                (index + count - 1) % count
            };
            self.activate(next);
        }
    }

    fn paste(&mut self, text: &str) {
        self.selecting_text = false;
        let editing_source =
            self.git.comparison.is_none() && !self.editor_is_preview(self.editor_side);
        match &mut self.overlay {
            Overlay::OpenPath { input, .. } => input.paste_single_line(text),
            Overlay::Git(dialog) => {
                if let GitDialog::Branch { input, .. } = dialog.as_mut() {
                    input.paste_single_line(text);
                }
            }
            Overlay::None
                if self.focus == Focus::Git && self.git.editing_message && !self.git.busy() =>
            {
                self.git.message.paste_single_line(text);
            }
            Overlay::None if self.focus == Focus::Terminal => {
                if let Some(console) = self.consoles.active_mut()
                    && let Err(error) = console.paste(text)
                {
                    self.set_status(Some(Message::error("terminal-error", error)));
                }
            }
            Overlay::None if self.focus == Focus::Editor && editing_source => {
                let slot = self.editor_view_slot(self.editor_side);
                if let Some(tab) = self.active_tab_mut() {
                    tab.document.buffer.paste(text);
                    tab.views[slot].reveal_cursor = true;
                }
            }
            _ => {}
        }
    }

    /// Routes text clipboard commands according to the focused control.
    fn clipboard_action(&mut self, action: ClipboardAction) {
        let editing_source =
            self.git.comparison.is_none() && !self.editor_is_preview(self.editor_side);
        let result = match &mut self.overlay {
            Overlay::OpenPath { input, .. } => action.apply(&mut self.clipboard, input, true),
            Overlay::Git(dialog) => match dialog.as_mut() {
                GitDialog::Branch { input, .. } => action.apply(&mut self.clipboard, input, true),
                _ => return,
            },
            Overlay::None
                if self.focus == Focus::Git && self.git.editing_message && !self.git.busy() =>
            {
                action.apply(&mut self.clipboard, &mut self.git.message, true)
            }
            Overlay::None if self.focus == Focus::Editor && editing_source => {
                let slot = self.editor_view_slot(self.editor_side);
                let Some(tab) = self
                    .active_tab_index()
                    .and_then(|index| self.tabs.get_mut(index))
                else {
                    return;
                };
                let result = action.apply(&mut self.clipboard, &mut tab.document.buffer, false);
                if result.is_ok() && action != ClipboardAction::Copy {
                    tab.views[slot].reveal_cursor = true;
                }
                result
            }
            Overlay::None if self.focus == Focus::Explorer && action == ClipboardAction::Copy => {
                let Some(entry) = self
                    .explorer
                    .as_ref()
                    .and_then(|explorer| explorer.selected_entry())
                else {
                    return;
                };
                self.clipboard.copy(&entry.path.to_string_lossy())
            }
            _ => return,
        };
        if let Err(error) = result {
            self.set_status(Some(Message::error("status-clipboard-error", error)));
        }
    }

    fn mouse(&mut self, mouse: MouseEvent, screen: &Screen) {
        let point = Position::new(mouse.column, mouse.row);
        let previous = self.pointer.replace(point);
        if mouse.kind == MouseEventKind::Down(MouseButton::Right)
            && matches!(self.overlay, Overlay::None)
            && let Some(index) = screen
                .git_buttons
                .iter()
                .find_map(|(action, area)| match action {
                    GitAction::ShowCommit(index) if area.contains(point) => Some(*index),
                    _ => None,
                })
        {
            self.git_action(GitAction::CommitDetails(index));
            return;
        }
        if matches!(
            mouse.kind,
            MouseEventKind::Down(_)
                | MouseEventKind::ScrollUp
                | MouseEventKind::ScrollDown
                | MouseEventKind::ScrollLeft
                | MouseEventKind::ScrollRight
        ) {
            self.dismiss_completion();
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            self.selecting_text = false;
        }
        if self.selecting_text {
            match mouse.kind {
                MouseEventKind::Drag(MouseButton::Left) => {
                    self.move_editor_pointer(point, screen, true);
                    return;
                }
                MouseEventKind::Up(MouseButton::Left) => {
                    self.selecting_text = false;
                    if previous != Some(point) {
                        self.move_editor_pointer(point, screen, true);
                    }
                    return;
                }
                _ => {}
            }
        }
        if self.panel_wheel(mouse.kind, point, screen) {
            self.scroll_drag = None;
            return;
        }
        if !self.handle_scroll(mouse.kind, mouse.modifiers, point, screen)
            && mouse.kind == MouseEventKind::Down(MouseButton::Left)
        {
            self.click(point, screen, mouse.modifiers.contains(KeyModifiers::SHIFT));
        }
    }

    fn panel_wheel(&mut self, kind: MouseEventKind, point: Position, screen: &Screen) -> bool {
        let delta = match kind {
            MouseEventKind::ScrollUp => -3,
            MouseEventKind::ScrollDown => 3,
            _ => return false,
        };
        match &mut self.overlay {
            Overlay::Menu { menu, selected } => {
                *selected = selected
                    .saturating_add_signed(delta)
                    .min(menu.items().len() - 1);
                true
            }
            Overlay::Git(dialog) => {
                match dialog.as_mut() {
                    GitDialog::Output { text, top, .. } => {
                        *top = top.saturating_add_signed(delta).min(
                            text.lines()
                                .count()
                                .saturating_sub(usize::from(screen.git_list.height)),
                        );
                    }
                    GitDialog::Choices {
                        items, selected, ..
                    } => {
                        *selected = selected.saturating_add_signed(delta).min(items.len() - 1);
                    }
                    _ => {}
                }
                true
            }
            Overlay::None if screen.git_panel.contains(point) => {
                self.git.scroll(delta, screen.git_list.height);
                true
            }
            Overlay::None if screen.terminal_panel.contains(point) => {
                if screen.console_list.contains(point) {
                    self.consoles.scroll_list(delta, screen.console_list.height);
                } else if let Some(grid) = screen.console_at(point)
                    && let Some(session) = self.consoles.sessions.get_mut(grid.index)
                {
                    session.console.scroll(-delta);
                }
                true
            }
            _ => false,
        }
    }

    /// Extends a held selection when the pointer remains beyond the text area.
    ///
    /// A step scrolls at most one visual row and one display column.
    pub(crate) fn scroll_text_selection(&mut self, screen: &Screen) -> bool {
        let Some(point) = self.selection_edge(screen) else {
            return false;
        };
        self.move_editor_pointer(point, screen, true);
        true
    }

    /// Returns the pointer outside the text area when a selection drag is active.
    pub(crate) fn selection_edge(&self, screen: &Screen) -> Option<Position> {
        let area = screen.editor_text;
        self.pointer
            .filter(|&point| self.selecting_text && !area.is_empty() && !area.contains(point))
    }

    fn move_editor_pointer(&mut self, point: Position, screen: &Screen, extend: bool) {
        self.move_editor_pointer_in(point, screen.editor_text, self.editor_side, extend);
    }

    fn move_editor_pointer_in(
        &mut self,
        point: Position,
        area: ratatui::layout::Rect,
        side: EditorSide,
        extend: bool,
    ) {
        let Some(index) = self.editor_tab_index(side) else {
            return;
        };
        let slot = self.editor_view_slot(side);
        let Some(tab) = self.tabs.get_mut(index).filter(|_| !area.is_empty()) else {
            return;
        };
        let view = &mut tab.views[slot];
        let visual = view
            .viewport
            .row(pointer_index(view.top, point.y, area.y, area.height));
        let column = pointer_index(view.left, point.x, area.x, area.width);
        tab.document
            .buffer
            .move_to(visual.line, visual.column(column), extend);
        view.reveal_cursor = true;
    }

    fn click(&mut self, point: Position, screen: &Screen, extend: bool) {
        if matches!(self.overlay, Overlay::None | Overlay::Menu { .. })
            && let Some((menu, _)) = screen
                .menu_buttons
                .iter()
                .find(|(_, area)| area.contains(point))
        {
            self.toggle_menu(*menu);
            return;
        }
        match &mut self.overlay {
            Overlay::Menu { .. } => {
                if let Some((item, _)) = screen
                    .menu_rows
                    .iter()
                    .find(|(_, area)| area.contains(point))
                {
                    self.choose_menu_item(*item);
                } else {
                    self.overlay = Overlay::None;
                }
                return;
            }
            Overlay::General(general) => {
                if screen.accept.contains(point) {
                    let preferences = general.preferences;
                    self.apply_preferences(preferences);
                } else if screen.cancel.contains(point) {
                    self.overlay = Overlay::None;
                } else if let Some(target) = screen
                    .general_fields
                    .iter()
                    .find(|target| target.area.contains(point))
                {
                    general.field = target.field;
                    if target.previous.contains(point) {
                        general.step(false);
                    } else if target.next.contains(point) {
                        general.step(true);
                    }
                }
                return;
            }
            Overlay::Editing { wrap_lines } => {
                if screen.accept.contains(point) {
                    let wrap_lines = *wrap_lines;
                    self.apply_editing(wrap_lines);
                } else if screen.cancel.contains(point) {
                    self.overlay = Overlay::None;
                } else if screen.wrap_toggle.contains(point) {
                    *wrap_lines = !*wrap_lines;
                }
                return;
            }
            Overlay::Shortcuts { .. } => {
                if screen.cancel.contains(point) {
                    self.overlay = Overlay::None;
                }
                return;
            }
            Overlay::OpenPath {
                input,
                left,
                browse_requested,
                ..
            } => {
                if screen.accept.contains(point) {
                    self.submit_path();
                } else if screen.browse.contains(point) {
                    *browse_requested = true;
                } else if screen.cancel.contains(point) {
                    self.overlay = Overlay::None;
                } else if screen.path_input.contains(point) {
                    input.move_to(
                        0,
                        *left + usize::from(point.x - screen.path_input.x),
                        extend,
                    );
                }
                return;
            }
            Overlay::ConfirmDiscard(action) => {
                if screen.accept.contains(point) {
                    let action = *action;
                    self.discard(action);
                } else if screen.cancel.contains(point) {
                    self.cancel_overlay();
                }
                return;
            }
            Overlay::Git(dialog) => {
                if screen.cancel.contains(point) {
                    self.overlay = Overlay::None;
                } else if screen.accept.contains(point) {
                    self.submit_git_dialog();
                } else if let GitDialog::Choices { selected, .. } = dialog.as_mut()
                    && let Some(&(index, _)) = screen
                        .git_choices
                        .iter()
                        .find(|(_, area)| area.contains(point))
                {
                    *selected = index;
                    self.submit_git_dialog();
                } else if let GitDialog::Branch { input, left } = dialog.as_mut()
                    && screen.git_input.contains(point)
                {
                    input.move_to(0, *left + usize::from(point.x - screen.git_input.x), extend);
                }
                return;
            }
            Overlay::None => {}
        }

        if screen.terminal_panel.contains(point) {
            if let Some(&(action, _)) = screen
                .console_buttons
                .iter()
                .find(|(_, area)| area.contains(point))
            {
                self.console_action(action);
            } else if let Some(grid) = screen.console_at(point) {
                self.console_action(ConsoleAction::Select(grid.index));
            }
        } else if screen.git_panel.contains(point) {
            self.focus = Focus::Git;
            self.git.editing_message = screen.git_input.contains(point);
            if self.git.editing_message {
                self.git.message.move_to(
                    0,
                    self.git.message_left + usize::from(point.x - screen.git_input.x),
                    extend,
                );
            } else if let Some(&(action, _)) = screen
                .git_buttons
                .iter()
                .find(|(_, area)| area.contains(point))
            {
                self.git_action(action);
            }
        } else if screen.comparison_close.contains(point) {
            self.git.close_comparison();
            self.focus = Focus::Editor;
        } else if screen.editor_split_button.contains(point) {
            self.toggle_editor_split();
        } else if screen.markdown_preview_button.contains(point) {
            self.command(Command::MarkdownPreview);
        } else if screen.markdown_side_button.contains(point) {
            self.command(Command::MarkdownPreviewToSide);
        } else if let Some(tab) = screen.tab_at(point) {
            if tab.close.contains(point) {
                self.request_discard(DiscardAction::CloseTab(tab.index));
            } else {
                self.activate(tab.index);
            }
        } else if screen.explorer.contains(point) {
            self.focus = Focus::Explorer;
            if screen.explorer_rows.contains(point)
                && let Some(explorer) = &mut self.explorer
            {
                let index = explorer.top + usize::from(point.y - screen.explorer_rows.y);
                if index < explorer.rows.len() {
                    explorer.select(index);
                    self.open_selected();
                }
            }
        } else if screen.editor.contains(point) {
            self.focus = Focus::Editor;
            if self.git.comparison.is_some() {
                return;
            }
            if let Some(view) = screen.editor_view_at(point) {
                let side = view.side;
                let text = view.text;
                self.focus_editor_side(side);
                if self.editor_is_preview(side) {
                    return;
                }
                if text.contains(point) && self.active_tab_index().is_some() {
                    self.move_editor_pointer_in(point, text, side, extend);
                    self.selecting_text = true;
                } else if !extend && let Some(tab) = self.active_tab_mut() {
                    tab.document.buffer.clear_selection();
                }
            }
        }
    }
}

fn scroll_index(index: usize, key: KeyCode, height: u16) -> usize {
    let page = usize::from(height).max(1);
    match key {
        KeyCode::Up => index.saturating_sub(1),
        KeyCode::Down => index.saturating_add(1),
        KeyCode::PageUp => index.saturating_sub(page),
        KeyCode::PageDown => index.saturating_add(page),
        KeyCode::Home => 0,
        KeyCode::End => usize::MAX,
        _ => index,
    }
}

/// Maps a pointer to the viewport or one cell beyond it for edge scrolling.
fn pointer_index(origin: usize, point: u16, start: u16, extent: u16) -> usize {
    if point < start {
        origin.saturating_sub(1)
    } else {
        origin + usize::from((point - start).min(extent))
    }
}

/// Shares editing and navigation between a document and the path field.
///
/// `page` enables vertical navigation in documents.
fn edit_text(buffer: &mut TextBuffer, key: KeyEvent, page: Option<isize>) {
    if let KeyCode::Char(character) = key.code {
        let character = character.to_ascii_lowercase();
        match (character, key.modifiers) {
            ('z', KeyModifiers::CONTROL) => return buffer.history_step(false),
            ('y', KeyModifiers::CONTROL) => return buffer.history_step(true),
            ('z', modifiers) if modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT => {
                return buffer.history_step(true);
            }
            _ => {}
        }
    }
    if key.modifiers == KeyModifiers::CONTROL && matches!(key.code, KeyCode::Char('a' | 'A')) {
        buffer.select_all();
        return;
    }
    if key.modifiers == KeyModifiers::CONTROL {
        match key.code {
            KeyCode::Backspace => return buffer.delete_word(false),
            KeyCode::Delete => return buffer.delete_word(true),
            _ => {}
        }
    }
    let extend = key.modifiers.contains(KeyModifiers::SHIFT);
    let modifiers = key.modifiers - KeyModifiers::SHIFT;
    if modifiers.is_empty() || modifiers == KeyModifiers::CONTROL {
        let by_word = modifiers == KeyModifiers::CONTROL;
        if let Some(movement) = movement(key.code, by_word, extend, page) {
            buffer.navigate(movement, extend);
            return;
        }
    }
    if !is_text_input(key.modifiers) {
        return;
    }
    match key.code {
        KeyCode::Esc => buffer.clear_selection(),
        KeyCode::Backspace => buffer.backspace(),
        KeyCode::Delete => buffer.delete(),
        KeyCode::Char(character) if !character.is_control() => buffer.type_character(character),
        _ => {}
    }
}

/// Ctrl selects word boundaries horizontally. With Shift, vertical movement
/// keeps the current display column and extends by one line at a time.
fn movement(code: KeyCode, control: bool, extend: bool, page: Option<isize>) -> Option<Movement> {
    Some(match (code, control) {
        (KeyCode::Left, true) => Movement::WordLeft,
        (KeyCode::Right, true) => Movement::WordRight,
        (KeyCode::Left, false) => Movement::Left,
        (KeyCode::Right, false) => Movement::Right,
        (KeyCode::Home, true) => Movement::DocumentStart,
        (KeyCode::End, true) => Movement::DocumentEnd,
        (KeyCode::Home, false) => Movement::LineStart,
        (KeyCode::End, false) => Movement::LineEnd,
        (KeyCode::Up, true) if page.is_some() && !extend => Movement::ParagraphUp,
        (KeyCode::Down, true) if page.is_some() && !extend => Movement::ParagraphDown,
        (KeyCode::Up, _) if page.is_some() => Movement::Rows(-1),
        (KeyCode::Down, _) if page.is_some() => Movement::Rows(1),
        (KeyCode::PageUp, false) => Movement::Rows(-page?),
        (KeyCode::PageDown, false) => Movement::Rows(page?),
        _ => return None,
    })
}

fn shortcut(key: KeyEvent) -> Option<Command> {
    let modifiers = key.modifiers;
    if key.code == KeyCode::F(9) {
        return match modifiers {
            KeyModifiers::NONE => Some(Command::MarkdownPreview),
            KeyModifiers::SHIFT => Some(Command::MarkdownPreviewToSide),
            _ => None,
        };
    }
    if key.code == KeyCode::F(4) && modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT {
        return Some(Command::CloseAllTabs);
    }
    let KeyCode::Char(character) = key.code else {
        return None;
    };
    match (character.to_ascii_lowercase(), modifiers) {
        ('o', KeyModifiers::CONTROL) => Some(Command::OpenFile),
        ('s', KeyModifiers::CONTROL) => Some(Command::Save),
        ('w', KeyModifiers::CONTROL) => Some(Command::CloseTab),
        ('q', KeyModifiers::CONTROL) => Some(Command::Quit),
        ('o', modifiers) if modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT => {
            Some(Command::OpenFolder)
        }
        ('s', modifiers) if modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT => {
            Some(Command::SaveAll)
        }
        _ => None,
    }
}

fn clipboard_shortcut(key: KeyEvent) -> Option<ClipboardAction> {
    if key.modifiers != KeyModifiers::CONTROL {
        return None;
    }
    match key.code {
        KeyCode::Char('c' | 'C') => Some(ClipboardAction::Copy),
        KeyCode::Char('x' | 'X') => Some(ClipboardAction::Cut),
        KeyCode::Char('v' | 'V') => Some(ClipboardAction::Paste),
        _ => None,
    }
}

/// Accepts printable AltGr input from layouts that report it as Ctrl+Alt.
fn is_text_input(modifiers: KeyModifiers) -> bool {
    let modifiers = modifiers - KeyModifiers::SHIFT;
    modifiers.is_empty() || modifiers == KeyModifiers::CONTROL | KeyModifiers::ALT
}
