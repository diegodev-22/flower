//! Routes mouse-wheel and scrollbar input to the visible scrollable view.

use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::layout::Position;

use crate::ui::{Screen, ScrollTarget};

use super::{App, Overlay, shortcut_count};

const SCROLL_LINES: isize = 3;

#[derive(Clone, Copy)]
enum Pane {
    Explorer,
    Editor,
    Shortcuts,
}

impl Pane {
    fn scrollbar(self, screen: &Screen) -> ScrollTarget {
        match self {
            Self::Explorer => screen.explorer_scroll,
            Self::Editor => screen.editor_scroll,
            Self::Shortcuts => screen.shortcut_scroll,
        }
    }
}

/// Keeps the mouse attached to one thumb until the left button is released.
#[derive(Clone, Copy)]
pub(super) struct ScrollDrag {
    pane: Pane,
    offset: u16,
}

impl App {
    /// Handles vertical mouse scrolling before clicks can select editor or tree content.
    pub(super) fn handle_scroll(
        &mut self,
        kind: MouseEventKind,
        point: Position,
        screen: &Screen,
    ) -> bool {
        match kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.scroll_drag = None;
                let Some(pane) = self.scroll_pane_at(point, screen) else {
                    return false;
                };
                let bar = pane.scrollbar(screen);
                if !bar.track.contains(point) {
                    return false;
                }
                let grabbed = bar.thumb.contains(point);
                let offset = if grabbed {
                    point.y - bar.thumb.y
                } else {
                    bar.thumb.height / 2
                };
                self.scroll_drag = Some(ScrollDrag { pane, offset });
                if !grabbed {
                    self.scroll_thumb(pane, point.y, offset, screen);
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some(drag) = self.scroll_drag else {
                    return false;
                };
                self.scroll_thumb(drag.pane, point.y, drag.offset, screen);
            }
            MouseEventKind::Up(MouseButton::Left) => return self.scroll_drag.take().is_some(),
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                self.scroll_drag = None;
                let Some(pane) = self.scroll_pane_at(point, screen) else {
                    return false;
                };
                let delta = if kind == MouseEventKind::ScrollUp {
                    -SCROLL_LINES
                } else {
                    SCROLL_LINES
                };
                self.scroll_view(pane, screen, |top| top.saturating_add_signed(delta));
            }
            _ => return false,
        }
        true
    }

    fn scroll_pane_at(&self, point: Position, screen: &Screen) -> Option<Pane> {
        match self.overlay {
            Overlay::None if screen.explorer.contains(point) => Some(Pane::Explorer),
            Overlay::None if screen.editor.contains(point) => Some(Pane::Editor),
            Overlay::Shortcuts { .. } if screen.shortcut_rows.contains(point) => {
                Some(Pane::Shortcuts)
            }
            _ => None,
        }
    }

    fn scroll_thumb(&mut self, pane: Pane, row: u16, offset: u16, screen: &Screen) {
        let bar = pane.scrollbar(screen);
        if bar.track.is_empty() {
            self.scroll_drag = None;
            return;
        }
        self.scroll_view(pane, screen, |_| {
            bar.top_at(row, offset.min(bar.thumb.height - 1))
        });
    }

    /// Moves the viewport without moving the selected file or the editor caret.
    fn scroll_view(&mut self, pane: Pane, screen: &Screen, position: impl FnOnce(usize) -> usize) {
        let (top, rows, height) = match (&mut self.overlay, pane) {
            (Overlay::None, Pane::Explorer) => {
                let Some(explorer) = &mut self.explorer else {
                    return;
                };
                explorer.reveal_selection = false;
                (
                    &mut explorer.top,
                    explorer.rows.len(),
                    screen.explorer_rows.height,
                )
            }
            (Overlay::None, Pane::Editor) => {
                let Some(tab) = self.active_tab_mut() else {
                    return;
                };
                tab.reveal_cursor = false;
                (
                    &mut tab.top,
                    tab.document.buffer.line_count(),
                    screen.editor_text.height,
                )
            }
            (Overlay::Shortcuts { top }, Pane::Shortcuts) => {
                (top, shortcut_count(), screen.shortcut_rows.height)
            }
            _ => return,
        };
        *top = position(*top).min(rows.saturating_sub(usize::from(height).max(1)));
    }
}
