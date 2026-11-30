//! Translates terminal input into workspace actions and text edits.
//!
//! Mouse hit targets come from the last rendered frame, so they use the
//! same geometry as the controls shown to the user.

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Position;

use super::{App, Command, Focus, Overlay};
use crate::{editor::text::TextBuffer, ui::Screen};

const SCROLL_LINES: isize = 3;

impl App {
    /// Handles presses and repeats, excluding the release events sent by Windows.
    pub(crate) fn handle(&mut self, event: Event, screen: &Screen) {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => self.key(key, screen),
            Event::Mouse(mouse) => self.mouse(mouse, screen),
            Event::Paste(text) => self.paste(&text),
            Event::Resize(..) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.reveal_cursor = true;
                }
                if let Some(explorer) = &mut self.explorer {
                    explorer.reveal_selection = true;
                }
            }
            Event::FocusGained => self.refresh(),
            _ => {}
        }
    }

    fn key(&mut self, key: KeyEvent, screen: &Screen) {
        if !matches!(self.overlay, Overlay::None) {
            self.overlay_key(key);
            return;
        }
        if let Some(command) = shortcut(key) {
            self.command(command);
            return;
        }
        if !is_text_input(key.modifiers) {
            return;
        }
        match key.code {
            KeyCode::F(5) => self.refresh(),
            KeyCode::F(6) => {
                self.focus = match self.focus {
                    Focus::Explorer => Focus::Editor,
                    Focus::Editor => Focus::Explorer,
                };
            }
            KeyCode::F(7) => self.cycle_tab(false),
            KeyCode::F(8) => self.cycle_tab(true),
            KeyCode::F(10) => self.toggle_menu(),
            _ if self.focus == Focus::Explorer => self.explorer_key(key.code, screen),
            _ => self.editor_key(key.code, screen),
        }
    }

    fn overlay_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.overlay = Overlay::None;
            return;
        }
        if !is_text_input(key.modifiers) {
            return;
        }
        match &mut self.overlay {
            Overlay::Menu { selected } => match key.code {
                KeyCode::Down => *selected = (*selected + 1) % Command::MENU.len(),
                KeyCode::Up => {
                    *selected = (*selected + Command::MENU.len() - 1) % Command::MENU.len()
                }
                KeyCode::Enter => {
                    let command = Command::MENU[*selected].0;
                    self.command(command);
                }
                KeyCode::F(10) => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::OpenPath { input, .. } => match key.code {
                KeyCode::Enter => self.submit_path(),
                code => edit_line(input, code),
            },
            Overlay::ConfirmQuit => match key.code {
                KeyCode::Char('y' | 'Y') => self.should_exit = true,
                KeyCode::Char('n' | 'N') | KeyCode::Enter => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::None => {}
        }
    }

    fn editor_key(&mut self, code: KeyCode, screen: &Screen) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let page = screen.editor_text.height.max(1) as isize;
        let buffer = &mut tab.document.buffer;
        match code {
            KeyCode::Up => buffer.move_vertical(-1),
            KeyCode::Down => buffer.move_vertical(1),
            KeyCode::PageUp => buffer.move_vertical(-page),
            KeyCode::PageDown => buffer.move_vertical(page),
            KeyCode::Enter => buffer.insert_newline(),
            KeyCode::Tab => buffer.insert("\t"),
            code => edit_line(buffer, code),
        }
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
                        self.status = format!("Cannot expand folder: {error}");
                    }
                }
            }
            KeyCode::Left => {
                if explorer
                    .selected_entry()
                    .is_some_and(|entry| entry.expanded)
                {
                    if let Err(error) = explorer.set_expanded(false) {
                        self.status = format!("Cannot collapse folder: {error}");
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
                self.status = format!("Cannot read folder: {error}");
            }
        } else {
            let result = entry
                .path
                .canonicalize()
                .and_then(|path| self.open_file(path));
            if let Err(error) = result {
                self.status = format!("Cannot open file: {error}");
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

    fn toggle_menu(&mut self) {
        self.overlay = if matches!(self.overlay, Overlay::Menu { .. }) {
            Overlay::None
        } else {
            Overlay::Menu { selected: 0 }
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
        match &mut self.overlay {
            Overlay::OpenPath { input, .. } => {
                if let Some(line) = text.lines().next() {
                    let line: String = line
                        .chars()
                        .filter(|character| !character.is_control())
                        .collect();
                    input.insert(&line);
                }
            }
            Overlay::None if self.focus == Focus::Editor => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.document.buffer.paste(text);
                    tab.reveal_cursor = true;
                }
            }
            _ => {}
        }
    }

    fn mouse(&mut self, mouse: MouseEvent, screen: &Screen) {
        let point = Position::new(mouse.column, mouse.row);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => self.click(point, screen),
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                if matches!(self.overlay, Overlay::None) =>
            {
                let delta = if mouse.kind == MouseEventKind::ScrollUp {
                    -SCROLL_LINES
                } else {
                    SCROLL_LINES
                };
                self.scroll(point, delta, screen);
            }
            _ => {}
        }
    }

    fn click(&mut self, point: Position, screen: &Screen) {
        match &mut self.overlay {
            Overlay::Menu { .. } => {
                if let Some((command, _)) = screen
                    .menu_rows
                    .iter()
                    .find(|(_, area)| area.contains(point))
                {
                    self.command(*command);
                } else {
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
                    input.move_to(0, *left + usize::from(point.x - screen.path_input.x));
                }
                return;
            }
            Overlay::ConfirmQuit => {
                if screen.accept.contains(point) {
                    self.should_exit = true;
                } else if screen.cancel.contains(point) {
                    self.overlay = Overlay::None;
                }
                return;
            }
            Overlay::None => {}
        }

        if screen.file_button.contains(point) {
            self.toggle_menu();
        } else if let Some((index, _)) = screen.tabs.iter().find(|(_, area)| area.contains(point)) {
            self.activate(*index);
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
            if screen.editor_text.contains(point)
                && let Some(tab) = self.active_tab_mut()
            {
                let row = tab.top + usize::from(point.y - screen.editor_text.y);
                let column = tab.left + usize::from(point.x - screen.editor_text.x);
                tab.document.buffer.move_to(row, column);
                tab.reveal_cursor = true;
            }
        }
    }

    fn scroll(&mut self, point: Position, delta: isize, screen: &Screen) {
        if screen.explorer.contains(point)
            && let Some(explorer) = &mut self.explorer
        {
            let last = explorer
                .rows
                .len()
                .saturating_sub(usize::from(screen.explorer_rows.height).max(1));
            explorer.top = explorer.top.saturating_add_signed(delta).min(last);
            explorer.reveal_selection = false;
        }
        if screen.editor.contains(point)
            && let Some(tab) = self.active_tab_mut()
        {
            let last = tab
                .document
                .buffer
                .line_count()
                .saturating_sub(usize::from(screen.editor_text.height).max(1));
            tab.top = tab.top.saturating_add_signed(delta).min(last);
            tab.reveal_cursor = false;
        }
    }
}

/// Shares single-line navigation and edits between the path field and editor.
fn edit_line(buffer: &mut TextBuffer, code: KeyCode) {
    match code {
        KeyCode::Left => buffer.move_left(),
        KeyCode::Right => buffer.move_right(),
        KeyCode::Home => buffer.move_start(),
        KeyCode::End => buffer.move_end(),
        KeyCode::Backspace => buffer.backspace(),
        KeyCode::Delete => buffer.delete(),
        KeyCode::Char(character) if !character.is_control() => {
            buffer.insert(character.encode_utf8(&mut [0; 4]));
        }
        _ => {}
    }
}

fn shortcut(key: KeyEvent) -> Option<Command> {
    let KeyCode::Char(character) = key.code else {
        return None;
    };
    let modifiers = key.modifiers;
    match (character.to_ascii_lowercase(), modifiers) {
        ('o', KeyModifiers::CONTROL) => Some(Command::OpenFile),
        ('s', KeyModifiers::CONTROL) => Some(Command::Save),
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

/// Accepts printable AltGr input from layouts that report it as Ctrl+Alt.
fn is_text_input(modifiers: KeyModifiers) -> bool {
    let modifiers = modifiers - KeyModifiers::SHIFT;
    modifiers.is_empty() || modifiers == KeyModifiers::CONTROL | KeyModifiers::ALT
}
