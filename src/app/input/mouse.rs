//! Dispatches pointer input through the last frame's hit targets.
//!
//! Text drags use visual rows and display columns. Scrollbars and pane
//! dividers are handled before ordinary clicks.
//! The captured editor side remains the selection target even when a drag
//! leaves its text area, so scrolling can extend that selection predictably.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use crate::{
    app::{
        App, Command, ConsoleAction, DiscardAction, EditorSide, ExplorerAction, Focus, GitAction,
        GitDialog, NewEntryKind, Overlay, SearchAction, SearchMode,
    },
    ui::Screen,
};

impl App {
    /// Returns the commit beneath the pointer when no modal or drag owns input.
    pub(crate) fn hovered_git_commit(&self, screen: &Screen) -> Option<(usize, Position)> {
        if !self.pointer_hover
            || !self.git_panel_available()
            || !matches!(self.overlay, Overlay::None)
            || self.scroll_drag.is_some()
            || self.selecting_text
        {
            return None;
        }
        let point = self.pointer?;
        Some((screen.git_commit_at(point)?, point))
    }

    /// Updates hover state and reports whether a different target is highlighted.
    pub(super) fn mouse_moved(&mut self, point: Position, screen: &Screen) -> bool {
        let hover_target = |point| {
            (
                screen
                    .tab_at(point)
                    .map(|tab| (tab.index, tab.close.contains(point))),
                screen.editor_split_button.contains(point),
                screen.markdown_preview_button.contains(point),
                screen.markdown_side_button.contains(point),
                screen.explorer_search.contains(point),
                screen.explorer_new_file.contains(point),
                screen.explorer_new_folder.contains(point),
                screen
                    .find_buttons
                    .iter()
                    .position(|(_, area)| area.contains(point)),
                screen
                    .search_buttons
                    .iter()
                    .position(|(_, area)| area.contains(point)),
            )
        };
        let (targets, selected) = match &mut self.overlay {
            Overlay::ExplorerMenu { selected, .. } => {
                (&screen.explorer_actions[..], Some(selected))
            }
            Overlay::Git(dialog) => match dialog.as_mut() {
                GitDialog::BranchMenu { selected, .. } => (&screen.git_choices[..], Some(selected)),
                _ => (&[][..], None),
            },
            _ => (&[][..], None),
        };
        let context_at = |point| {
            targets
                .iter()
                .find(|(_, area)| area.contains(point))
                .map(|(index, _)| *index)
        };
        let previous_context = self.pointer.and_then(context_at);
        let context = context_at(point);
        if let (Some(selected), Some(index)) = (selected, context) {
            *selected = index;
        }
        let previous = self.pointer.map(hover_target);
        let previous_commit = self.hovered_git_commit(screen);
        let panes = |point| {
            (
                screen.explorer.contains(point),
                screen.search_pane.contains(point),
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
        self.pointer_hover = true;
        previous != Some(hover_target(point))
            || previous_panes != panes(point)
            || previous_context != context
            || previous_commit != self.hovered_git_commit(screen)
    }

    /// Handles pointer input other than ordinary hover movement.
    pub(super) fn mouse(&mut self, mouse: MouseEvent, screen: &Screen) {
        let point = Position::new(mouse.column, mouse.row);
        if screen.git_tooltip_last > 0
            && let Some((index, _)) = self.hovered_git_commit(screen)
            && screen.git_commit_at(point) == Some(index)
        {
            let delta = match mouse.kind {
                MouseEventKind::ScrollUp => -3,
                MouseEventKind::ScrollDown => 3,
                _ => 0,
            };
            if delta != 0 {
                self.pointer = Some(point);
                self.git.hover.scroll(delta, screen.git_tooltip_last);
                return;
            }
        }
        let previous = self.pointer.replace(point);
        self.pointer_hover = false;
        if mouse.kind == MouseEventKind::Down(MouseButton::Right) {
            if self.forward_console_mouse(mouse, screen) {
                return;
            }
            self.right_click(point, screen);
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
        if self.forward_console_mouse(mouse, screen) {
            return;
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

    /// Routes tracked mouse input to the child terminal instead of the workbench.
    pub(super) fn forward_console_mouse(&mut self, mouse: MouseEvent, screen: &Screen) -> bool {
        if !matches!(self.overlay, Overlay::None) {
            return false;
        }
        let point = Position::new(mouse.column, mouse.row);
        let captured = matches!(mouse.kind, MouseEventKind::Drag(_) | MouseEventKind::Up(_))
            .then_some(self.console_mouse_capture)
            .flatten();
        let wheel = matches!(
            mouse.kind,
            MouseEventKind::ScrollUp
                | MouseEventKind::ScrollDown
                | MouseEventKind::ScrollLeft
                | MouseEventKind::ScrollRight
        );
        let grid = captured
            .and_then(|index| screen.console_grids.iter().find(|grid| grid.index == index))
            .or_else(|| screen.console_cells_at(point));
        let grid = grid.or_else(|| wheel.then(|| screen.console_at(point)).flatten());
        let Some(grid) = grid else {
            if matches!(mouse.kind, MouseEventKind::Up(_)) {
                self.console_mouse_capture = None;
            }
            return false;
        };
        if grid.cells.is_empty() {
            return false;
        }
        let column = point.x.clamp(grid.cells.left(), grid.cells.right() - 1) - grid.cells.x + 1;
        let row = point.y.clamp(grid.cells.top(), grid.cells.bottom() - 1) - grid.cells.y + 1;
        let index = grid.index;
        let event_kind = mouse.kind;
        let result = self.consoles.sessions.get_mut(index).map(|session| {
            let console = &mut session.console;
            let mouse_mode = console.screen().mouse_protocol_mode();
            if mouse_mode == vt100::MouseProtocolMode::None
                && matches!(
                    event_kind,
                    MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                )
                && console.screen().alternate_screen()
            {
                let key = if event_kind == MouseEventKind::ScrollUp {
                    KeyCode::PageUp
                } else {
                    KeyCode::PageDown
                };
                console
                    .key(KeyEvent::new(key, KeyModifiers::NONE))
                    .map(|()| true)
            } else if captured.is_some() && mouse_mode == vt100::MouseProtocolMode::None {
                Ok(true)
            } else {
                console.mouse(mouse, column, row)
            }
        });
        let handled = match result {
            Some(Ok(handled)) => handled || captured.is_some(),
            Some(Err(error)) => {
                self.set_status(Some(crate::i18n::Message::error("terminal-error", error)));
                true
            }
            None => captured.is_some(),
        };
        if matches!(event_kind, MouseEventKind::Down(_)) && handled {
            self.console_mouse_capture = Some(index);
        } else if matches!(event_kind, MouseEventKind::Up(_)) {
            self.console_mouse_capture = None;
        }
        if handled {
            self.consoles.active = index;
            self.focus = crate::app::Focus::Terminal;
            self.pointer = Some(point);
            self.pointer_hover = false;
            self.scroll_drag = None;
        }
        handled
    }

    fn right_click(&mut self, point: Position, screen: &Screen) {
        if matches!(self.overlay, Overlay::ExplorerMenu { .. })
            || matches!(&self.overlay, Overlay::Git(dialog) if matches!(dialog.as_ref(), GitDialog::BranchMenu { .. }))
        {
            self.cancel_overlay();
        } else if !matches!(self.overlay, Overlay::None) {
            return;
        }
        if !self.settings.preferences.hide_explorer
            && screen.explorer_rows.contains(point)
            && self.explorer_menu(usize::from(point.y - screen.explorer_rows.y), point)
        {
            return;
        }
        if self.git_panel_available()
            && screen
                .git_buttons
                .iter()
                .any(|(action, area)| *action == GitAction::SwitchBranch && area.contains(point))
        {
            self.git_branch_menu(point);
        } else if let Some(index) = screen.git_commit_at(point) {
            self.git_action(GitAction::CommitDetails(index));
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

    /// Resolves terminal cells to a caret location in the requested editor side.
    ///
    /// The viewport accounts for wrapping and continuation indentation before
    /// the buffer converts the logical column to a grapheme boundary.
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
        let Some(tab) = self
            .tabs
            .get_mut(index)
            .and_then(crate::app::Tab::text_mut)
            .filter(|_| !area.is_empty())
        else {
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

    /// Dispatches a left click, giving menus and dialogs priority over panes.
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
                    self.apply_general();
                } else if screen.cancel.contains(point) {
                    self.overlay = Overlay::None;
                } else if let Some(target) = screen
                    .general_fields
                    .iter()
                    .find(|target| target.area.contains(point))
                {
                    general.field = target.field;
                    #[cfg(windows)]
                    if target.slider.contains(point)
                        && let Some(crate::app::TransparencyDraft::Slider { current, .. }) =
                            &mut general.transparency
                    {
                        let end = u32::from(target.slider.width.saturating_sub(1)).max(1);
                        let column = u32::from(point.x - target.slider.x);
                        *current = ((column * 100 + end / 2) / end) as u8;
                    }
                    if target.previous.contains(point) {
                        general.step(false);
                    } else if target.next.contains(point) {
                        general.step(true);
                    }
                }
                return;
            }
            Overlay::Editing(editing) => {
                if screen.accept.contains(point) {
                    let preferences = editing.preferences;
                    self.apply_preferences(preferences);
                } else if screen.cancel.contains(point) {
                    self.overlay = Overlay::None;
                } else if let Some(target) = screen.editing_fields.iter().find(|target| {
                    target.area.contains(point)
                        || target.previous.contains(point)
                        || target.value.contains(point)
                        || target.next.contains(point)
                }) {
                    editing.field = target.option;
                    if target.previous.contains(point)
                        || target.value.contains(point)
                        || target.next.contains(point)
                    {
                        editing.toggle();
                    }
                }
                return;
            }
            Overlay::Shortcuts(_) => {
                self.shortcut_editor_click(point, screen);
                return;
            }
            Overlay::Find(find) => {
                if screen.find_input.contains(point) {
                    let column = find.left + usize::from(point.x - screen.find_input.x);
                    find.input.move_to(0, column, extend);
                } else if let Some(&(action, _)) = screen
                    .find_buttons
                    .iter()
                    .find(|(_, area)| area.contains(point))
                {
                    self.document_find_action(action);
                } else if !screen.find_popup.contains(point) {
                    self.cancel_overlay();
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
            Overlay::EntryName { input, left, .. } => {
                if screen.accept.contains(point) {
                    self.submit_entry_name();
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
            Overlay::ExplorerMenu { target, .. } => {
                if let Some(&(index, _)) = screen
                    .explorer_actions
                    .iter()
                    .find(|(_, area)| area.contains(point))
                {
                    let action = ExplorerAction::items(target.directory)[index];
                    self.choose_explorer_action(action);
                } else {
                    self.cancel_overlay();
                }
                return;
            }
            Overlay::DeleteEntry { .. } => {
                if screen.accept.contains(point) {
                    self.submit_delete_entry();
                } else if screen.cancel.contains(point) {
                    self.cancel_overlay();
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
                if let GitDialog::BranchMenu { selected, .. } = dialog.as_mut() {
                    if let Some(&(index, _)) = screen
                        .git_choices
                        .iter()
                        .find(|(_, area)| area.contains(point))
                    {
                        *selected = index;
                        self.submit_git_dialog();
                    } else {
                        self.cancel_overlay();
                    }
                    return;
                }
                if matches!(dialog.as_ref(), GitDialog::GithubSetup { .. }) {
                    if let Some(&(action, _)) = screen
                        .github_setup_buttons
                        .iter()
                        .find(|(_, area)| area.contains(point))
                    {
                        self.github_setup_action(action);
                    }
                } else if screen.cancel.contains(point) {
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
                } else if let GitDialog::Branch { input, left, .. } = dialog.as_mut()
                    && screen.git_input.contains(point)
                {
                    input.move_to(0, *left + usize::from(point.x - screen.git_input.x), extend);
                }
                return;
            }
            Overlay::None => {}
        }

        if screen.explorer_search.contains(point) {
            if self.search.open {
                self.search_action(SearchAction::Close);
            } else {
                self.open_search(SearchMode::All);
            }
        } else if screen.explorer_new_file.contains(point) {
            self.prompt_create_entry(NewEntryKind::File);
        } else if screen.explorer_new_folder.contains(point) {
            self.prompt_create_entry(NewEntryKind::Folder);
        } else if screen.terminal_panel.contains(point) {
            if let Some(&(action, _)) = screen
                .console_buttons
                .iter()
                .find(|(_, area)| area.contains(point))
            {
                self.console_action(action);
            } else if let Some(grid) = screen.console_at(point) {
                self.console_action(ConsoleAction::Select(grid.index));
            }
        } else if self.git_panel_available() && screen.git_panel.contains(point) {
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
        } else if (self.explorer_available() && screen.explorer.contains(point))
            || screen.search_pane.contains(point)
        {
            self.focus = Focus::Explorer;
            if screen.search_input.contains(point) {
                let column = self.search.left + usize::from(point.x - screen.search_input.x);
                self.search.input.move_to(0, column, extend);
            } else if let Some(&(action, _)) = screen
                .search_buttons
                .iter()
                .find(|(_, area)| area.contains(point))
            {
                self.search_action(action);
            } else if screen.search_results.contains(point) {
                let index = self.search.top + usize::from(point.y - screen.search_results.y);
                if index < self.search.results.matches.len() {
                    self.search.select(index);
                    self.open_search_match(index);
                }
            } else if screen.explorer_rows.contains(point)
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
                } else if !extend && let Some(tab) = self.active_text_mut() {
                    tab.document.buffer.clear_selection();
                }
            }
        }
    }
}

fn pointer_index(origin: usize, point: u16, start: u16, extent: u16) -> usize {
    if point < start {
        origin.saturating_sub(1)
    } else {
        origin + usize::from((point - start).min(extent))
    }
}
