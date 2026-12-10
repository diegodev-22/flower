//! Records frame geometry for input hit-testing and cursor placement.
//!
//! Renderers fill this snapshot as they draw; input uses the same terminal
//! cell coordinates without having to reconstruct the layout.
//! Rebuild the snapshot each frame so hidden panes and clipped controls do
//! not keep mouse targets from an earlier layout.

use std::sync::Arc;

use image::RgbaImage;
use ratatui::{
    layout::{Position, Rect},
    style::Color,
};

use crate::{
    app::{
        ConsoleAction, EditorSide, FindAction, GeneralField, GitAction, GithubSetupAction, Menu,
        MenuItem, SearchAction,
    },
    settings::EditingOption,
};

use super::ScrollTarget;

/// The visible targets for mouse input; hidden targets have empty rectangles.
#[derive(Default)]
pub(crate) struct Screen {
    pub(crate) topbar: Rect,
    pub(crate) menu_reveal_area: Rect,
    pub(crate) menu_buttons: Vec<(Menu, Rect)>,
    pub(crate) explorer: Rect,
    pub(crate) search_pane: Rect,
    pub(crate) explorer_search: Rect,
    pub(crate) explorer_new_file: Rect,
    pub(crate) explorer_new_folder: Rect,
    pub(crate) explorer_actions: Vec<(usize, Rect)>,
    pub(crate) explorer_rows: Rect,
    pub(crate) explorer_scroll: ScrollTarget,
    pub(crate) explorer_horizontal: ScrollTarget,
    pub(crate) explorer_left_limit: usize,
    pub(crate) search_input: Rect,
    pub(crate) search_buttons: Vec<(SearchAction, Rect)>,
    pub(crate) search_results: Rect,
    pub(crate) search_scroll: ScrollTarget,
    pub(crate) editor: Rect,
    pub(crate) find_popup: Rect,
    pub(crate) find_input: Rect,
    pub(crate) find_buttons: Vec<(FindAction, Rect)>,
    pub(crate) editor_views: Vec<EditorViewTarget>,
    pub(crate) image_views: Vec<ImageTarget>,
    pub(super) native_images: bool,
    pub(crate) editor_text: Rect,
    pub(super) editor_caret: Option<Position>,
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
    pub(crate) shortcut_bindings: Vec<(usize, Rect)>,
    pub(crate) shortcut_reset: Rect,
    pub(crate) shortcut_scroll: ScrollTarget,
    pub(crate) path_input: Rect,
    pub(crate) accept: Rect,
    pub(crate) browse: Rect,
    pub(crate) cancel: Rect,
    pub(crate) editing_fields: Vec<EditingTarget>,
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
    pub(crate) git_tooltip_last: usize,
    pub(super) git_tooltip_area: Rect,
    pub(crate) git_choices: Vec<(usize, Rect)>,
    pub(crate) github_setup_buttons: Vec<(GithubSetupAction, Rect)>,
}

/// An image pane that the terminal can paint at pixel resolution.
pub(crate) struct ImageTarget {
    pub(crate) side: EditorSide,
    pub(crate) area: Rect,
    pub(crate) raster: Arc<RgbaImage>,
    pub(crate) background: Color,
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
    /// Cell area sent to the PTY, excluding the adjacent scroll bar.
    pub(crate) cells: Rect,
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
    #[cfg(windows)]
    pub(crate) slider: Rect,
}

/// The label and three mouse targets for one Editing selector.
pub(crate) struct EditingTarget {
    pub(crate) option: EditingOption,
    pub(crate) area: Rect,
    pub(crate) previous: Rect,
    pub(crate) value: Rect,
    pub(crate) next: Rect,
}

impl Screen {
    /// Width of the sidebar currently sharing horizontal space with the editor.
    pub(crate) fn sidebar_width(&self) -> u16 {
        [self.explorer, self.git_panel, self.search_pane]
            .into_iter()
            .filter(|area| !area.is_empty())
            .map(|area| area.width)
            .max()
            .unwrap_or_default()
    }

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

    /// Returns the history index only for a visible commit.
    pub(crate) fn git_commit_at(&self, point: Position) -> Option<usize> {
        if !self.git_list.contains(point) {
            return None;
        }
        self.git_buttons
            .iter()
            .find_map(|(action, area)| match action {
                GitAction::ShowCommit(index) if area.contains(point) => Some(*index),
                _ => None,
            })
    }

    pub(crate) fn console_at(&self, point: Position) -> Option<&ConsoleGridTarget> {
        self.console_grids
            .iter()
            .find(|grid| grid.area.contains(point))
    }

    pub(crate) fn console_cells_at(&self, point: Position) -> Option<&ConsoleGridTarget> {
        self.console_grids
            .iter()
            .find(|grid| grid.cells.contains(point))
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
