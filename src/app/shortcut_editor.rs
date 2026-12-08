//! Manages keyboard shortcut selection, capture, and feedback in Settings.
//!
//! The dialog keeps fixed navigation and a fixed Escape key so it remains
//! usable while changing the shortcuts used elsewhere in the workbench.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use ratatui::layout::Position;

use crate::{
    i18n::{Language, Message},
    settings::shortcuts::{Chord, SHORTCUT_ROWS, ShortcutError, ShortcutRow, binding},
    ui::Screen,
};

use super::{App, Overlay, reveal};

#[derive(Default)]
pub(crate) struct ShortcutEditor {
    pub(crate) top: usize,
    pub(crate) selected: Option<usize>,
    pub(crate) capturing: bool,
    pub(crate) notice: Option<Message>,
}

impl ShortcutEditor {
    fn select(&mut self, code: KeyCode, page: usize) {
        let last = shortcut_count() - 1;
        let start = self
            .selected
            .filter(|&row| (self.top..self.top + page).contains(&row));
        let target = match code {
            KeyCode::Up => start.map_or(self.top, |row| row.saturating_sub(1)),
            KeyCode::Down => start.map_or(self.top, |row| (row + 1).min(last)),
            KeyCode::PageUp => start.unwrap_or(self.top).saturating_sub(page),
            KeyCode::PageDown => (start.unwrap_or(self.top) + page).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => return,
        };
        let selected = if matches!(code, KeyCode::Up | KeyCode::PageUp | KeyCode::End) {
            (0..=target).rev().find(|&row| binding(row).is_some())
        } else {
            (target..=last).find(|&row| binding(row).is_some())
        };
        if let Some(row) = selected {
            self.selected = Some(row);
            self.top = reveal(self.top, row, page).min(shortcut_count().saturating_sub(page));
            self.notice = None;
        }
    }
}

impl App {
    pub(super) fn shortcut_editor_key(&mut self, key: KeyEvent, screen: &Screen) {
        let Overlay::Shortcuts(editor) = &mut self.overlay else {
            return;
        };
        if key.code == KeyCode::Esc && key.modifiers.is_empty() {
            self.leave_shortcut_capture();
        } else if editor.capturing {
            if key.kind == KeyEventKind::Press {
                self.save_shortcut_edit(Some(Chord::from_event(key)));
            }
        } else if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Enter if key.kind == KeyEventKind::Press => {
                    if editor.selected.is_some() {
                        editor.capturing = true;
                        editor.notice = None;
                    }
                }
                KeyCode::Delete if key.kind == KeyEventKind::Press => self.save_shortcut_edit(None),
                code => editor.select(code, usize::from(screen.shortcut_rows.height).max(1)),
            }
        }
    }

    pub(super) fn shortcut_editor_click(&mut self, point: Position, screen: &Screen) {
        let Overlay::Shortcuts(editor) = &mut self.overlay else {
            return;
        };
        if screen.cancel.contains(point) {
            self.leave_shortcut_capture();
        } else if screen.shortcut_reset.contains(point) {
            self.save_shortcut_edit(None);
        } else if let Some(&(row, _)) = screen
            .shortcut_bindings
            .iter()
            .find(|(_, area)| area.contains(point))
        {
            editor.selected = Some(row);
            editor.capturing = true;
            editor.notice = None;
        }
    }

    fn leave_shortcut_capture(&mut self) {
        if let Overlay::Shortcuts(editor) = &mut self.overlay
            && editor.capturing
        {
            editor.capturing = false;
            editor.notice = None;
        } else {
            self.overlay = Overlay::None;
        }
    }

    fn save_shortcut_edit(&mut self, chord: Option<Chord>) {
        let Overlay::Shortcuts(editor) = &mut self.overlay else {
            return;
        };
        let Some(row) = editor.selected else { return };
        let result = self.settings.save_shortcut(row, chord);
        editor.capturing = result.is_err() && chord.is_some();
        editor.notice = Some(match result {
            Ok(()) => Message::new("shortcuts-saved"),
            Err(ShortcutError::Reserved) => Message::new("shortcuts-reserved"),
            Err(ShortcutError::Storage) => Message::new("shortcuts-save-failed"),
            Err(ShortcutError::Conflict { row }) => {
                let language = self.settings.preferences.language;
                let section = SHORTCUT_ROWS[..row]
                    .iter()
                    .rev()
                    .find_map(|entry| match entry {
                        ShortcutRow::Heading(label) => Some(*label),
                        ShortcutRow::Binding(_) => None,
                    })
                    .unwrap_or("shortcuts-section-interface");
                let action = binding(row)
                    .map(|item| shortcut_title(item, language))
                    .unwrap_or_default();
                Message::new("shortcuts-conflict")
                    .with("action", action)
                    .with("section", language.text(section))
            }
        });
    }
}

pub(crate) fn shortcut_count() -> usize {
    SHORTCUT_ROWS.len()
}

pub(crate) fn shortcut_title(
    item: &crate::settings::shortcuts::Binding,
    language: Language,
) -> String {
    let action = language.text(item.label);
    if item.variant {
        format!("{action} ({})", item.default)
    } else {
        action.into_owned()
    }
}
