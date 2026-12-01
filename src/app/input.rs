//! Translates terminal input into workspace actions and text edits.
//!
//! Mouse hit targets come from the last rendered frame, so they use the
//! same geometry as the controls shown to the user.

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Position;

use super::{
    App, Command, DiscardAction, Focus, Menu, Overlay, clipboard::ClipboardAction, shortcut_count,
};
use crate::{
    editor::text::{Movement, TextBuffer},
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
                    screen
                        .tab_at(point)
                        .map(|tab| (tab.index, tab.close.contains(point)))
                };
                let previous = self.pointer.and_then(hover_target);
                let panes = |point| {
                    (
                        screen.explorer.contains(point),
                        screen.editor.contains(point),
                        screen.pane_divider.contains(point).then_some(point),
                    )
                };
                let previous_panes = self.pointer.map(panes).unwrap_or_default();
                self.pointer = Some(point);
                return previous != hover_target(point) || previous_panes != panes(point);
            }
            Event::Mouse(mouse) => self.mouse(mouse, screen),
            Event::Paste(text) => self.paste(&text),
            Event::Resize(..) => {
                self.scroll_drag = None;
                self.selecting_text = false;
                if let Some(tab) = self.active_tab_mut() {
                    tab.reveal_cursor = true;
                }
                if let Some(explorer) = &mut self.explorer {
                    explorer.reveal_selection = true;
                }
            }
            Event::FocusGained => self.refresh(),
            Event::FocusLost => {
                self.pointer = None;
                self.scroll_drag = None;
                self.selecting_text = false;
            }
            _ => return false,
        }
        true
    }

    fn key(&mut self, key: KeyEvent, screen: &Screen) {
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
            KeyCode::F(5) if key.modifiers.is_empty() => self.refresh(),
            KeyCode::F(6) if key.modifiers.is_empty() => {
                self.focus = match self.focus {
                    Focus::Explorer => Focus::Editor,
                    Focus::Editor => Focus::Explorer,
                };
            }
            KeyCode::F(7) if key.modifiers.is_empty() => self.cycle_tab(false),
            KeyCode::F(8) if key.modifiers.is_empty() => self.cycle_tab(true),
            KeyCode::F(10) if key.modifiers.is_empty() => self.toggle_menu(Menu::File),
            _ if self.focus == Focus::Editor => self.editor_key(key, screen),
            _ if key.modifiers.is_empty() => self.explorer_key(key.code, screen),
            _ => {}
        }
    }

    fn overlay_key(&mut self, key: KeyEvent, screen: &Screen) {
        if key.code == KeyCode::Esc {
            self.overlay = Overlay::None;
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
                    *menu = menu.other();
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
            Overlay::OpenPath { input, .. } => match key.code {
                KeyCode::Enter if key.modifiers.is_empty() => self.submit_path(),
                _ => edit_text(input, key, None),
            },
            Overlay::ConfirmDiscard(action) if is_text_input(key.modifiers) => match key.code {
                KeyCode::Char(character)
                    if character.eq_ignore_ascii_case(&yes)
                        || character.eq_ignore_ascii_case(&'y') =>
                {
                    let action = *action;
                    self.discard(action);
                }
                KeyCode::Char('n' | 'N') | KeyCode::Enter => self.overlay = Overlay::None,
                _ => {}
            },
            _ => {}
        }
    }

    fn editor_key(&mut self, key: KeyEvent, screen: &Screen) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let page = screen.editor_text.height.max(1) as isize;
        let modifiers = key.modifiers - KeyModifiers::SHIFT;
        let extend = key.modifiers.contains(KeyModifiers::SHIFT);
        if tab.viewport.is_wrapped()
            && (modifiers.is_empty() || modifiers == KeyModifiers::CONTROL)
            && let Some(Movement::Rows(rows)) = movement(
                key.code,
                modifiers == KeyModifiers::CONTROL,
                extend,
                Some(page),
            )
        {
            let (line, column) = tab.document.buffer.position();
            let (row, column) = tab.viewport.caret(line, column);
            let target = row
                .saturating_add_signed(rows)
                .min(tab.viewport.row_count - 1);
            let visual = tab.viewport.row(target);
            let buffer = &mut tab.document.buffer;
            let preferred = buffer.visual_column(column);
            buffer.move_to_visual_row(visual.line, visual.column(preferred), preferred, extend);
            tab.reveal_cursor = true;
            return;
        }
        edit_text(&mut tab.document.buffer, key, Some(page));
        tab.reveal_cursor = true;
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
                        self.status = Some(Message::error("status-expand-error", error));
                    }
                }
            }
            KeyCode::Left => {
                if explorer
                    .selected_entry()
                    .is_some_and(|entry| entry.expanded)
                {
                    if let Err(error) = explorer.set_expanded(false) {
                        self.status = Some(Message::error("status-collapse-error", error));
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
                self.status = Some(Message::error("status-folder-error", error));
            }
        } else {
            let result = entry
                .path
                .canonicalize()
                .and_then(|path| self.open_file(path));
            if let Err(error) = result {
                self.status = Some(Message::error("status-file-error", error));
            }
        }
    }

    fn submit_path(&mut self) {
        let Overlay::OpenPath { command, input, .. } = &self.overlay else {
            return;
        };
        let (command, text) = (*command, input.as_str().to_owned());
        if self.open_path(command, &text) {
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
        if let Some(index) = self.active {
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
        match &mut self.overlay {
            Overlay::OpenPath { input, .. } => input.paste_single_line(text),
            Overlay::None if self.focus == Focus::Editor => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.document.buffer.paste(text);
                    tab.reveal_cursor = true;
                }
            }
            _ => {}
        }
    }

    /// Routes text clipboard commands according to the focused control.
    fn clipboard_action(&mut self, action: ClipboardAction) {
        let result = match &mut self.overlay {
            Overlay::OpenPath { input, .. } => action.apply(&mut self.clipboard, input, true),
            Overlay::None if self.focus == Focus::Editor => {
                let Some(tab) = self.active.and_then(|index| self.tabs.get_mut(index)) else {
                    return;
                };
                let result = action.apply(&mut self.clipboard, &mut tab.document.buffer, false);
                if result.is_ok() && action != ClipboardAction::Copy {
                    tab.reveal_cursor = true;
                }
                result
            }
            Overlay::None if action == ClipboardAction::Copy => {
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
            self.status = Some(Message::error("status-clipboard-error", error));
        }
    }

    fn mouse(&mut self, mouse: MouseEvent, screen: &Screen) {
        let point = Position::new(mouse.column, mouse.row);
        let previous = self.pointer.replace(point);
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
        if !self.handle_scroll(mouse.kind, mouse.modifiers, point, screen)
            && mouse.kind == MouseEventKind::Down(MouseButton::Left)
        {
            self.click(point, screen, mouse.modifiers.contains(KeyModifiers::SHIFT));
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
        let area = screen.editor_text;
        let Some(tab) = self.active_tab_mut().filter(|_| !area.is_empty()) else {
            return;
        };
        let visual = tab
            .viewport
            .row(pointer_index(tab.top, point.y, area.y, area.height));
        let column = pointer_index(tab.left, point.x, area.x, area.width);
        tab.document
            .buffer
            .move_to(visual.line, visual.column(column), extend);
        tab.reveal_cursor = true;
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
            Overlay::OpenPath { input, left, .. } => {
                if screen.accept.contains(point) {
                    self.submit_path();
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
                    self.overlay = Overlay::None;
                }
                return;
            }
            Overlay::None => {}
        }

        if let Some(tab) = screen.tab_at(point) {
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
            if screen.editor_text.contains(point) && self.active.is_some() {
                self.move_editor_pointer(point, screen, extend);
                self.selecting_text = true;
            } else if !extend && let Some(tab) = self.active_tab_mut() {
                tab.document.buffer.clear_selection();
            }
        }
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
/// Only documents accept line breaks, tabs, and vertical navigation.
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
        KeyCode::Enter if page.is_some() => buffer.insert_newline(),
        KeyCode::Tab if page.is_some() => buffer.insert("\t"),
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
