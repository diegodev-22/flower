//! Routes mouse-wheel and scrollbar input to the visible scrollable view.

use crossterm::event::{KeyModifiers, MouseButton, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::i18n::Message;
use crate::ui::{Axis, MIN_CONSOLE_GRID_WIDTH, Screen, ScrollTarget, clamp_explorer_width};

use super::{App, Focus, Overlay, shortcut_count};

const SCROLL_LINES: isize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
    Explorer,
    Editor,
    Shortcuts,
}

impl Pane {
    fn scrollbar(self, axis: Axis, screen: &Screen) -> ScrollTarget {
        match (self, axis) {
            (Self::Explorer, Axis::Vertical) => screen.explorer_scroll,
            (Self::Explorer, Axis::Horizontal) => screen.explorer_horizontal,
            (Self::Editor, Axis::Vertical) => screen.editor_scroll,
            (Self::Editor, Axis::Horizontal) => screen.editor_horizontal,
            (Self::Shortcuts, _) => screen.shortcut_scroll,
        }
    }
}

/// Keeps the mouse attached to one thumb until the left button is released.
#[derive(Clone, Copy)]
pub(super) enum ScrollDrag {
    Bar {
        pane: Pane,
        axis: Axis,
        offset: u16,
    },
    Divider {
        offset: i32,
        resized: bool,
    },
    Panel {
        panel: crate::ui::Panel,
        bottom: u16,
    },
    ConsoleSplit,
}

impl App {
    /// Locates the resize indicator while hovering or dragging the divider.
    pub(crate) fn divider_pointer(&self, divider: Rect) -> Option<Position> {
        if divider.is_empty() || !matches!(self.overlay, Overlay::None) {
            return None;
        }
        let point = self.pointer?;
        match self.scroll_drag {
            Some(ScrollDrag::Divider { .. }) if divider.width > 1 => {
                return Some(Position::new(
                    point.x.clamp(divider.left(), divider.right() - 1),
                    point.y.clamp(divider.top(), divider.bottom() - 1),
                ));
            }
            Some(ScrollDrag::ConsoleSplit) if divider.width == 1 => {
                return Some(Position::new(
                    point.x.clamp(divider.left(), divider.right() - 1),
                    point.y.clamp(divider.top(), divider.bottom() - 1),
                ));
            }
            Some(ScrollDrag::Divider { .. } | ScrollDrag::ConsoleSplit) => return None,
            _ => {}
        }
        divider.contains(point).then_some(point)
    }

    /// Keeps a pane's bars visible only while hovered or while dragging one of them.
    pub(crate) fn show_scrollbars(&self, focus: Focus, area: Rect) -> bool {
        let pane = match focus {
            Focus::Explorer => Pane::Explorer,
            Focus::Editor => Pane::Editor,
            Focus::Terminal | Focus::Git => return false,
        };
        matches!(self.overlay, Overlay::None)
            && (self.pointer.is_some_and(|point| area.contains(point))
                || matches!(self.scroll_drag, Some(ScrollDrag::Bar { pane: target, .. }) if target == pane))
    }

    /// Handles mouse scrolling and resizing before clicks can select content.
    pub(super) fn handle_scroll(
        &mut self,
        kind: MouseEventKind,
        modifiers: KeyModifiers,
        point: Position,
        screen: &Screen,
    ) -> bool {
        match kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.scroll_drag = None;
                if matches!(self.overlay, Overlay::None)
                    && screen.console_split_divider.contains(point)
                {
                    self.scroll_drag = Some(ScrollDrag::ConsoleSplit);
                    return true;
                }
                if matches!(self.overlay, Overlay::None)
                    && let Some((panel, bottom)) = screen.panel_divider_at(point)
                {
                    self.scroll_drag = Some(ScrollDrag::Panel { panel, bottom });
                    return true;
                }
                if matches!(self.overlay, Overlay::None) && screen.pane_divider.contains(point) {
                    let offset = i32::from(point.x) - i32::from(screen.editor.x);
                    self.scroll_drag = Some(ScrollDrag::Divider {
                        offset,
                        resized: false,
                    });
                    return true;
                }
                let Some(pane) = self.scroll_pane_at(point, screen) else {
                    return false;
                };
                let Some(bar) = [Axis::Vertical, Axis::Horizontal]
                    .into_iter()
                    .map(|axis| pane.scrollbar(axis, screen))
                    .find(|bar| bar.track.contains(point))
                else {
                    return false;
                };
                let axis = bar.axis;
                let grabbed = bar.thumb.contains(point);
                let offset = if grabbed {
                    axis.position(point) - axis.position(bar.thumb.as_position())
                } else {
                    axis.extent(bar.thumb) / 2
                };
                self.scroll_drag = Some(ScrollDrag::Bar { pane, axis, offset });
                if !grabbed {
                    self.scroll_thumb(pane, bar, point, offset, screen);
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => match self.scroll_drag {
                Some(ScrollDrag::Bar { pane, axis, offset }) => {
                    self.scroll_thumb(pane, pane.scrollbar(axis, screen), point, offset, screen);
                }
                Some(ScrollDrag::Divider { offset, .. }) => {
                    let width = i32::from(point.x) - i32::from(screen.explorer.x) - offset;
                    let available = screen.editor.right() - screen.explorer.x;
                    if !screen.pane_divider.is_empty() {
                        self.explorer_width = Some(clamp_explorer_width(width, available));
                        self.scroll_drag = Some(ScrollDrag::Divider {
                            offset,
                            resized: true,
                        });
                        if let Some(tab) = self.active_tab_mut() {
                            tab.reveal_cursor = true;
                        }
                    }
                }
                Some(ScrollDrag::Panel { panel, bottom }) => {
                    let height = Some(bottom.saturating_sub(point.y));
                    match panel {
                        crate::ui::Panel::Terminal => {
                            self.consoles.height = height;
                            if let Some(tab) = self.active_tab_mut() {
                                tab.reveal_cursor = true;
                            }
                        }
                        crate::ui::Panel::Git => self.git.height = height,
                    }
                }
                Some(ScrollDrag::ConsoleSplit) => {
                    let (Some((_, left)), Some((_, right))) =
                        (screen.console_grids.first(), screen.console_grids.get(1))
                    else {
                        return false;
                    };
                    let total_width = left.width.saturating_add(right.width).saturating_add(1);
                    let maximum = total_width.saturating_sub(1 + MIN_CONSOLE_GRID_WIDTH);
                    if maximum >= MIN_CONSOLE_GRID_WIDTH {
                        self.consoles.split_width = Some(
                            point
                                .x
                                .saturating_sub(left.x)
                                .clamp(MIN_CONSOLE_GRID_WIDTH, maximum),
                        );
                    }
                }
                None => return false,
            },
            MouseEventKind::Up(MouseButton::Left) => {
                let Some(drag) = self.scroll_drag.take() else {
                    return false;
                };
                if matches!(drag, ScrollDrag::Divider { resized: true, .. })
                    && let Some(width) = self.explorer_width
                    && let Err(error) = self.settings.remember_explorer_width(width)
                {
                    self.status = Some(Message::error("status-explorer-width-not-saved", error));
                }
                return true;
            }
            MouseEventKind::ScrollUp
            | MouseEventKind::ScrollDown
            | MouseEventKind::ScrollLeft
            | MouseEventKind::ScrollRight => {
                self.scroll_drag = None;
                let Some(pane) = self.scroll_pane_at(point, screen) else {
                    return false;
                };
                let delta = if matches!(kind, MouseEventKind::ScrollUp | MouseEventKind::ScrollLeft)
                {
                    -SCROLL_LINES
                } else {
                    SCROLL_LINES
                };
                let axis = if matches!(
                    kind,
                    MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight
                ) || modifiers.contains(KeyModifiers::SHIFT)
                {
                    Axis::Horizontal
                } else {
                    Axis::Vertical
                };
                self.scroll_view(pane, axis, screen, |origin| {
                    origin.saturating_add_signed(delta)
                });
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

    fn scroll_thumb(
        &mut self,
        pane: Pane,
        bar: ScrollTarget,
        point: Position,
        offset: u16,
        screen: &Screen,
    ) {
        if bar.track.is_empty() {
            self.scroll_drag = None;
            return;
        }
        self.scroll_view(pane, bar.axis, screen, |_| {
            bar.origin_at(point, offset.min(bar.axis.extent(bar.thumb) - 1))
        });
    }

    /// Moves the viewport without moving the selected file or the editor caret.
    fn scroll_view(
        &mut self,
        pane: Pane,
        axis: Axis,
        screen: &Screen,
        position: impl FnOnce(usize) -> usize,
    ) {
        let (origin, last) = match (&mut self.overlay, pane) {
            (Overlay::None, Pane::Explorer) => {
                let Some(explorer) = &mut self.explorer else {
                    return;
                };
                explorer.reveal_selection = false;
                match axis {
                    Axis::Vertical => (
                        &mut explorer.top,
                        last_row(explorer.rows.len(), screen.explorer_rows),
                    ),
                    Axis::Horizontal => (&mut explorer.left, screen.explorer_left_limit),
                }
            }
            (Overlay::None, Pane::Editor) => {
                let Some(tab) = self.active_tab_mut() else {
                    return;
                };
                tab.reveal_cursor = false;
                match axis {
                    Axis::Vertical => (
                        &mut tab.top,
                        last_row(tab.viewport.row_count, screen.editor_text),
                    ),
                    Axis::Horizontal => (&mut tab.left, screen.editor_left_limit),
                }
            }
            (Overlay::Shortcuts { top }, Pane::Shortcuts) if axis == Axis::Vertical => {
                (top, last_row(shortcut_count(), screen.shortcut_rows))
            }
            _ => return,
        };
        *origin = position(*origin).min(last);
    }
}

fn last_row(rows: usize, area: Rect) -> usize {
    rows.saturating_sub(usize::from(area.height).max(1))
}
