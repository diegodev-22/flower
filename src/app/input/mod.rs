//! Routes terminal events to the keyboard and mouse handlers.
//!
//! Both handlers invoke the same feature commands. Hit tests use the geometry
//! returned by the last frame.
//! Keeping dispatch in the application lets workbench tests submit terminal
//! events and use the same command paths as interactive sessions.

use std::time::Instant;

mod keyboard;
mod mouse;

use crossterm::event::{Event, KeyEventKind, MouseEventKind};
use ratatui::layout::Position;

use crate::ui::Screen;

use super::{App, Overlay};

impl App {
    /// Handles input and returns whether the workbench needs to be redrawn.
    pub(crate) fn handle(&mut self, event: Event, screen: &Screen) -> bool {
        let query_revision = self.search.input.revision();
        let find_revision = match &self.overlay {
            Overlay::Find(find) => Some(find.input.revision()),
            _ => None,
        };
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                self.scroll_drag = None;
                self.console_mouse_capture = None;
                self.selecting_text = false;
                self.pointer = None;
                self.key(key, screen);
            }
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::Moved => {
                let point = Position::new(mouse.column, mouse.row);
                let over_menu = screen.menu_reveal_area.contains(point)
                    || screen
                        .menu_rows
                        .iter()
                        .any(|(_, area)| area.contains(point));
                if over_menu && self.scroll_drag.is_none() && !self.selecting_text {
                    self.touch_menu(Instant::now());
                }
                if self.forward_console_mouse(mouse, screen) {
                    return true;
                }
                return self.mouse_moved(point, screen);
            }
            Event::Mouse(mouse) => {
                if screen
                    .topbar
                    .contains(Position::new(mouse.column, mouse.row))
                {
                    self.touch_menu(Instant::now());
                }
                self.mouse(mouse, screen);
            }
            Event::Paste(text) => {
                self.dismiss_completion();
                self.paste(&text);
            }
            Event::Resize(..) => {
                self.scroll_drag = None;
                self.console_mouse_capture = None;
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
                self.console_mouse_capture = None;
                self.selecting_text = false;
            }
            _ => return false,
        }
        if self.search.input.revision() != query_revision && self.search.open {
            self.search.request(Instant::now());
        }
        if let (Some(revision), Overlay::Find(find)) = (find_revision, &self.overlay)
            && revision != find.input.revision()
        {
            self.request_document_find();
        }
        true
    }
}
