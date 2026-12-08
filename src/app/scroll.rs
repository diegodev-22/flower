//! Routes mouse-wheel and scrollbar input to the visible scrollable view.
//!
//! Hit tests use the last frame's terminal-cell rectangles. Drag state keeps
//! the chosen target and grab position between frames, even when the pointer
//! moves outside the original rectangle.

use crossterm::event::{KeyModifiers, MouseButton, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::i18n::Message;
use crate::settings::ExplorerSide;
use crate::ui::{
    Axis, MIN_CONSOLE_GRID_WIDTH, MIN_SPLIT_EDITOR_WIDTH, Screen, ScrollTarget,
    clamp_explorer_width,
};

use super::{App, EditorSide, Focus, Overlay, shortcut_count};

const SCROLL_LINES: isize = 3;

/// Identifies the view whose scroll origin can change independently.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
    Explorer,
    Search,
    Editor(EditorSide),
    Console(usize),
    Git,
    Shortcuts,
}

impl Pane {
    fn scrollbar(self, axis: Axis, screen: &Screen) -> ScrollTarget {
        match (self, axis) {
            (Self::Explorer, Axis::Vertical) => screen.explorer_scroll,
            (Self::Explorer, Axis::Horizontal) => screen.explorer_horizontal,
            (Self::Search, Axis::Vertical) => screen.search_scroll,
            (Self::Editor(side), Axis::Vertical) => screen
                .editor_view(side)
                .map_or(ScrollTarget::default(), |view| view.scroll),
            (Self::Editor(side), Axis::Horizontal) => screen
                .editor_view(side)
                .map_or(ScrollTarget::default(), |view| view.horizontal),
            (Self::Console(index), Axis::Vertical) => screen
                .console_grids
                .iter()
                .find(|grid| grid.index == index)
                .map_or_else(ScrollTarget::default, |grid| grid.scroll),
            (Self::Git, Axis::Vertical) => screen.git_scroll,
            (Self::Console(_) | Self::Git | Self::Search, Axis::Horizontal) => {
                ScrollTarget::default()
            }
            (Self::Shortcuts, _) => screen.shortcut_scroll,
        }
    }
}

/// Captures a scrollbar thumb or pane divider until the left button is released.
#[derive(Clone, Copy)]
pub(super) enum ScrollDrag {
    Bar {
        pane: Pane,
        axis: Axis,
        offset: u16,
    },
    Divider {
        start_x: u16,
        width: u16,
        resized: bool,
    },
    Panel {
        panel: crate::ui::Panel,
        bottom: u16,
        offset: u16,
    },
    ConsoleSplit {
        x: u16,
    },
    EditorSplit {
        x: u16,
    },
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
            Some(ScrollDrag::ConsoleSplit { x }) if divider.width == 1 && divider.x == x => {
                return Some(Position::new(
                    point.x.clamp(divider.left(), divider.right() - 1),
                    point.y.clamp(divider.top(), divider.bottom() - 1),
                ));
            }
            Some(ScrollDrag::EditorSplit { x }) if divider.width == 1 && divider.x == x => {
                return Some(Position::new(
                    point.x.clamp(divider.left(), divider.right() - 1),
                    point.y.clamp(divider.top(), divider.bottom() - 1),
                ));
            }
            Some(
                ScrollDrag::Divider { .. }
                | ScrollDrag::ConsoleSplit { .. }
                | ScrollDrag::EditorSplit { .. },
            ) => return None,
            _ => {}
        }
        divider.contains(point).then_some(point)
    }

    /// Keeps a pane's bars visible only while hovered or while dragging one of them.
    pub(crate) fn show_scrollbars(&self, focus: Focus, area: Rect) -> bool {
        if focus == Focus::Editor {
            return self.show_editor_scrollbars(self.editor_side, area);
        }
        if focus != Focus::Explorer {
            return false;
        }
        matches!(self.overlay, Overlay::None)
            && (self.pointer.is_some_and(|point| area.contains(point))
                || matches!(
                    self.scroll_drag,
                    Some(ScrollDrag::Bar {
                        pane: Pane::Explorer | Pane::Search,
                        ..
                    })
                ))
    }

    /// Shows only the scrollbars belonging to the hovered or dragged editor group.
    pub(crate) fn show_editor_scrollbars(&self, side: EditorSide, area: Rect) -> bool {
        matches!(self.overlay, Overlay::None | Overlay::Find(_))
            && (self.pointer.is_some_and(|point| area.contains(point))
                || matches!(self.scroll_drag, Some(ScrollDrag::Bar { pane: Pane::Editor(target), .. }) if target == side))
    }

    /// Handles mouse scrolling and resizing before clicks can select content.
    ///
    /// Returns `true` when a scrollbar, view, or divider consumed the event.
    /// The caller can route an unconsumed button press to an ordinary control.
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
                    && screen.editor_split_divider.contains(point)
                {
                    self.scroll_drag = Some(ScrollDrag::EditorSplit {
                        x: screen.editor_split_divider.x,
                    });
                    return true;
                }
                if matches!(self.overlay, Overlay::None)
                    && screen.console_split_divider.contains(point)
                {
                    self.scroll_drag = Some(ScrollDrag::ConsoleSplit {
                        x: screen.console_split_divider.x,
                    });
                    return true;
                }
                if matches!(self.overlay, Overlay::None)
                    && let Some((panel, bottom, boundary)) = screen.panel_divider_at(point)
                {
                    let offset = boundary.saturating_sub(point.y);
                    self.scroll_drag = Some(ScrollDrag::Panel {
                        panel,
                        bottom,
                        offset,
                    });
                    return true;
                }
                if matches!(self.overlay, Overlay::None) && screen.pane_divider.contains(point) {
                    self.scroll_drag = Some(ScrollDrag::Divider {
                        start_x: point.x,
                        width: screen.sidebar_width(),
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
                Some(ScrollDrag::Divider { start_x, width, .. })
                    if !screen.pane_divider.is_empty() =>
                {
                    let delta = i32::from(point.x) - i32::from(start_x);
                    let width_delta = match self.settings.preferences.explorer_side {
                        ExplorerSide::Left => delta,
                        ExplorerSide::Right => -delta,
                    };
                    let available = screen.editor.width + screen.sidebar_width();
                    self.explorer_width = Some(clamp_explorer_width(
                        i32::from(width) + width_delta,
                        available,
                    ));
                    self.scroll_drag = Some(ScrollDrag::Divider {
                        start_x,
                        width,
                        resized: true,
                    });
                    self.reveal_editor_cursors();
                }
                Some(ScrollDrag::Divider { .. }) => {}
                Some(ScrollDrag::Panel {
                    panel,
                    bottom,
                    offset,
                }) => {
                    let height = Some(bottom.saturating_sub(point.y.saturating_add(offset)));
                    match panel {
                        crate::ui::Panel::Terminal => {
                            self.consoles.height = height;
                            self.reveal_editor_cursors();
                        }
                        crate::ui::Panel::Git => self.git.height = height,
                    }
                }
                Some(ScrollDrag::ConsoleSplit { .. }) => {
                    let [left, right] = screen.console_grids.as_slice() else {
                        return false;
                    };
                    let (left, right) = (left.area, right.area);
                    let total_width = left.width.saturating_add(right.width).saturating_add(1);
                    let maximum = total_width.saturating_sub(1 + MIN_CONSOLE_GRID_WIDTH);
                    if maximum >= MIN_CONSOLE_GRID_WIDTH {
                        let width = point
                            .x
                            .saturating_sub(left.x)
                            .clamp(MIN_CONSOLE_GRID_WIDTH, maximum);
                        self.consoles.split_width = Some(width);
                        self.scroll_drag = Some(ScrollDrag::ConsoleSplit { x: left.x + width });
                    }
                }
                Some(ScrollDrag::EditorSplit { .. }) => {
                    let (Some(primary), Some(secondary)) = (
                        screen.editor_view(EditorSide::Primary),
                        screen.editor_view(EditorSide::Secondary),
                    ) else {
                        return false;
                    };
                    let total_width = primary
                        .area
                        .width
                        .saturating_add(secondary.area.width)
                        .saturating_add(1);
                    let maximum = total_width.saturating_sub(1 + MIN_SPLIT_EDITOR_WIDTH);
                    if maximum >= MIN_SPLIT_EDITOR_WIDTH {
                        let width = point
                            .x
                            .saturating_sub(primary.area.x)
                            .clamp(MIN_SPLIT_EDITOR_WIDTH, maximum);
                        self.editor_split_width = Some(width);
                        self.scroll_drag = Some(ScrollDrag::EditorSplit {
                            x: primary.area.x + width,
                        });
                        self.reveal_editor_cursors();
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
                    self.set_status(Some(Message::error(
                        "status-explorer-width-not-saved",
                        error,
                    )));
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
            Overlay::None if self.git_panel_available() && screen.git_panel.contains(point) => {
                Some(Pane::Git)
            }
            Overlay::None if screen.terminal_panel.contains(point) => screen
                .console_at(point)
                .map(|grid| Pane::Console(grid.index)),
            Overlay::None if screen.search_pane.contains(point) => Some(Pane::Search),
            Overlay::None if self.explorer_available() && screen.explorer.contains(point) => {
                Some(if self.search.open {
                    Pane::Search
                } else {
                    Pane::Explorer
                })
            }
            Overlay::None if screen.editor.contains(point) => screen
                .editor_view_at(point)
                .map(|view| Pane::Editor(view.side)),
            Overlay::Find(_) if !screen.find_popup.contains(point) => screen
                .editor_view_at(point)
                .map(|view| Pane::Editor(view.side)),
            Overlay::Shortcuts(_) if screen.shortcut_rows.contains(point) => Some(Pane::Shortcuts),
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
        let origin = bar.origin_at(point, offset.min(bar.axis.extent(bar.thumb) - 1));
        if let Pane::Console(index) = pane {
            if let Some(session) = self.consoles.sessions.get_mut(index) {
                session.console.scroll_to(origin);
            }
        } else {
            self.scroll_view(pane, bar.axis, screen, |_| origin);
        }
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
            (Overlay::None, Pane::Search) if axis == Axis::Vertical => {
                self.search.reveal_selection = false;
                let last = last_row(self.search.results.matches.len(), screen.search_results);
                (&mut self.search.top, last)
            }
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
            (Overlay::None | Overlay::Find(_), Pane::Editor(side)) => {
                let Some(target) = screen.editor_view(side) else {
                    return;
                };
                if let Some(comparison) = &mut self.git.comparison {
                    match axis {
                        Axis::Vertical => {
                            comparison.top = position(comparison.top)
                                .min(target.preview_last.unwrap_or_default());
                        }
                        Axis::Horizontal => {
                            comparison.left = position(comparison.left).min(target.left_limit);
                        }
                    }
                    return;
                }
                let Some(tab_index) = self.editor_tab_index(side) else {
                    return;
                };
                if self.editor_is_preview(side) {
                    if axis == Axis::Vertical {
                        self.scroll_markdown(side, screen, position);
                    }
                    return;
                }
                let slot = self.editor_view_slot(side);
                let Some(tab) = self.tabs.get_mut(tab_index).and_then(super::Tab::text_mut) else {
                    return;
                };
                let view = &mut tab.views[slot];
                view.reveal_cursor = false;
                match axis {
                    Axis::Vertical => (
                        &mut view.top,
                        last_row(view.viewport.row_count, target.text),
                    ),
                    Axis::Horizontal => (&mut view.left, target.left_limit),
                }
            }
            (Overlay::Shortcuts(editor), Pane::Shortcuts) if axis == Axis::Vertical => (
                &mut editor.top,
                last_row(shortcut_count(), screen.shortcut_rows),
            ),
            (Overlay::None, Pane::Git) if axis == Axis::Vertical => {
                let last = self.git.last_row(screen.git_list.height);
                (&mut self.git.top, last)
            }
            _ => return,
        };
        *origin = position(*origin).min(last);
    }
}

fn last_row(rows: usize, area: Rect) -> usize {
    rows.saturating_sub(usize::from(area.height).max(1))
}
