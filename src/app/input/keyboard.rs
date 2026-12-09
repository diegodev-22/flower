//! Routes keystrokes and clipboard input to the focused pane or dialog.
//!
//! Completion gets the first chance to consume navigation keys. An active
//! overlay or focused shell can then receive keys that would otherwise act on
//! the editor or workbench.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::{
    app::{
        App, BRANCH_MENU_ACTIONS, Command, ConsoleAction, EditorSide, ExplorerAction, FindAction,
        Focus, GitAction, GitDialog, GithubSetupAction, Menu, Overlay, SearchAction, SearchMode,
        clipboard::ClipboardAction,
    },
    editor::text::{Indentation, Movement, TextBuffer},
    i18n::Message,
    settings::{EditingOption, shortcuts::KeyContext},
    ui::Screen,
};

impl App {
    /// Dispatches a key press using current focus and the last rendered geometry.
    ///
    /// The rendered areas supply page lengths and identify available split
    /// views. Modal dialogs and focused shells have their own key handling.
    pub(super) fn key(&mut self, key: KeyEvent, screen: &Screen) {
        if matches!(self.overlay, Overlay::Shortcuts(_)) {
            self.shortcut_editor_key(key, screen);
            return;
        }
        let context = self.key_context();
        let mut original = key;
        if matches!(context, KeyContext::Discard)
            && key.modifiers.is_empty()
            && matches!(key.code, KeyCode::Char(character) if character.eq_ignore_ascii_case(&self.language().yes_key()))
        {
            original.code = KeyCode::Char('y');
        }
        let Some(key) = self.settings.shortcuts.translate(original, context) else {
            if matches!(context, KeyContext::Terminal) {
                self.forward_terminal_key(original);
            }
            return;
        };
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
                if matches!(key.code, KeyCode::Char('v' | 'V'))
                    && key.modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT
                {
                    let result = self
                        .clipboard
                        .read()
                        .map_err(std::io::Error::other)
                        .and_then(|text| {
                            self.consoles
                                .active_mut()
                                .map_or(Ok(()), |console| console.paste(&text))
                        });
                    if let Err(error) = result {
                        self.set_status(Some(Message::error("terminal-error", error)));
                    }
                } else {
                    self.forward_terminal_key(original);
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
                self.refresh_project_search();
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
                    Focus::Editor | Focus::Terminal if self.git_panel_available() => Focus::Git,
                    _ if self.explorer_available() => Focus::Explorer,
                    _ => {
                        if self.git.comparison.is_none() && screen.editor_views.len() == 2 {
                            self.focus_editor_side(EditorSide::Primary);
                        }
                        Focus::Editor
                    }
                };
            }
            KeyCode::F(7) if key.modifiers.is_empty() => self.cycle_tab(false),
            KeyCode::F(8) if key.modifiers.is_empty() => self.cycle_tab(true),
            KeyCode::F(10) if key.modifiers.is_empty() => self.toggle_menu(Menu::File),
            _ if self.search_focused() => self.search_key(key, screen),
            _ if self.focus == Focus::Editor => self.editor_key(key, screen),
            _ if self.focus == Focus::Git => self.git_key(key, screen),
            _ if self.focus == Focus::Explorer && key.modifiers.is_empty() => {
                self.explorer_key(key.code, screen)
            }
            _ => {}
        }
    }

    fn forward_terminal_key(&mut self, key: KeyEvent) {
        if let Some(console) = self.consoles.active_mut()
            && let Err(error) = console.key(key)
        {
            self.set_status(Some(Message::error("terminal-error", error)));
        }
    }

    fn key_context(&self) -> KeyContext {
        match &self.overlay {
            Overlay::Menu { .. } => KeyContext::Menu,
            Overlay::Find(_) => KeyContext::Find,
            Overlay::General(_) | Overlay::Editing(_) | Overlay::Shortcuts(_) => {
                KeyContext::Settings
            }
            Overlay::OpenPath { .. } => KeyContext::Path,
            Overlay::EntryName { .. } => KeyContext::DialogInput,
            Overlay::DeleteEntry { .. } | Overlay::ConfirmDiscard(_) => KeyContext::Discard,
            Overlay::ExplorerMenu { .. } => KeyContext::Choices,
            Overlay::Git(dialog) => match dialog.as_ref() {
                GitDialog::Branch { .. } => KeyContext::DialogInput,
                GitDialog::ConfirmDeleteBranch(_) => KeyContext::Discard,
                GitDialog::GithubSetup { .. } => KeyContext::GithubSetup,
                _ => KeyContext::Choices,
            },
            Overlay::None => match self.focus {
                Focus::Explorer if self.search_focused() => KeyContext::Search,
                Focus::Explorer => KeyContext::Explorer,
                Focus::Git if self.git.editing_message => KeyContext::GitInput,
                Focus::Git => KeyContext::Git,
                Focus::Terminal => KeyContext::Terminal,
                Focus::Editor
                    if self.git.comparison.is_some()
                        || self.editor_is_preview(self.editor_side) =>
                {
                    KeyContext::Preview
                }
                Focus::Editor => KeyContext::Editor,
            },
        }
    }

    fn overlay_key(&mut self, key: KeyEvent, screen: &Screen) {
        if matches!(self.overlay, Overlay::Menu { .. }) {
            self.touch_menu(std::time::Instant::now());
        }
        if key.code == KeyCode::Esc {
            self.cancel_overlay();
            return;
        }
        match &mut self.overlay {
            Overlay::Find(find) => {
                let action = match (key.code, key.modifiers) {
                    (KeyCode::Enter, KeyModifiers::NONE) => FindAction::Next,
                    (KeyCode::Enter, KeyModifiers::SHIFT) => FindAction::Previous,
                    (KeyCode::Char('c' | 'C'), KeyModifiers::ALT) => FindAction::MatchCase,
                    (KeyCode::Char('w' | 'W'), KeyModifiers::ALT) => FindAction::WholeWord,
                    _ => {
                        if shortcut(key) == Some(Command::FindInDocument) {
                            find.input.select_all();
                        } else {
                            edit_text(&mut find.input, key, None);
                        }
                        return;
                    }
                };
                self.document_find_action(action);
            }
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
            Overlay::Editing(editing) if key.modifiers.is_empty() => match key.code {
                KeyCode::Up => editing.switch_field(false),
                KeyCode::Down | KeyCode::Tab => editing.switch_field(true),
                KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right => editing.toggle(),
                KeyCode::Enter => {
                    let preferences = editing.preferences;
                    self.apply_preferences(preferences);
                }
                _ => {}
            },
            Overlay::Editing(editing)
                if key.code == KeyCode::BackTab && key.modifiers == KeyModifiers::SHIFT =>
            {
                editing.switch_field(false);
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
            Overlay::EntryName { input, .. } => match key.code {
                KeyCode::Enter if key.modifiers.is_empty() => self.submit_entry_name(),
                _ => edit_text(input, key, None),
            },
            Overlay::ExplorerMenu {
                target, selected, ..
            } if key.modifiers.is_empty() => {
                let items = ExplorerAction::items(target.directory);
                match key.code {
                    KeyCode::Enter => {
                        let action = items[*selected];
                        self.choose_explorer_action(action);
                    }
                    KeyCode::Up => *selected = (*selected + items.len() - 1) % items.len(),
                    KeyCode::Down => *selected = (*selected + 1) % items.len(),
                    _ => {}
                }
            }
            Overlay::DeleteEntry { .. } if is_text_input(key.modifiers) => match key.code {
                KeyCode::Char('y' | 'Y') => {
                    self.submit_delete_entry();
                }
                KeyCode::Char('n' | 'N') | KeyCode::Enter => self.cancel_overlay(),
                _ => {}
            },
            Overlay::Git(dialog) if matches!(dialog.as_ref(), GitDialog::GithubSetup { .. }) => {
                if key.modifiers.is_empty() {
                    match key.code {
                        KeyCode::Enter | KeyCode::Char('1') => {
                            self.github_setup_action(GithubSetupAction::CopyInstall);
                        }
                        KeyCode::Char('2') => {
                            self.github_setup_action(GithubSetupAction::CopySignIn);
                        }
                        _ => {}
                    }
                }
            }
            Overlay::Git(dialog)
                if matches!(dialog.as_ref(), GitDialog::ConfirmDeleteBranch(_)) =>
            {
                if is_text_input(key.modifiers) {
                    match key.code {
                        KeyCode::Char('y' | 'Y') if !screen.accept.is_empty() => {
                            self.submit_git_dialog()
                        }
                        KeyCode::Char('n' | 'N') | KeyCode::Enter => self.cancel_overlay(),
                        _ => {}
                    }
                }
            }
            Overlay::Git(dialog) => {
                if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                    self.submit_git_dialog();
                    return;
                }
                match dialog.as_mut() {
                    GitDialog::GithubSetup { .. } | GitDialog::ConfirmDeleteBranch(_) => {}
                    GitDialog::Branch { input, .. } => edit_text(input, key, None),
                    GitDialog::BranchMenu { selected, .. } => match key.code {
                        KeyCode::Up => {
                            *selected = (*selected + BRANCH_MENU_ACTIONS.len() - 1)
                                % BRANCH_MENU_ACTIONS.len()
                        }
                        KeyCode::Down => *selected = (*selected + 1) % BRANCH_MENU_ACTIONS.len(),
                        _ => {}
                    },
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
                KeyCode::Char('y' | 'Y') => {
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
        if self.editor_is_preview(side) {
            if let Some(view) = screen.editor_view(side)
                && (key.modifiers.is_empty()
                    || (key.modifiers == KeyModifiers::CONTROL
                        && matches!(key.code, KeyCode::Home | KeyCode::End)))
            {
                self.scroll_markdown(side, screen, |top| {
                    scroll_index(top, key.code, view.area.height.saturating_sub(1))
                });
            }
            return;
        }
        if key.code == KeyCode::Insert && key.modifiers.is_empty() {
            if let Some(tab) = self.active_text_mut() {
                tab.document.buffer.toggle_overwrite_mode();
            }
            return;
        }
        let slot = self.editor_view_slot(self.editor_side);
        let indentation = match self.active_language() {
            Some(language) if language.server == crate::lsp::Server::Python => Indentation::Python,
            Some(_) => Indentation::Braces,
            None => Indentation::Plain,
        };
        let auto_close = self
            .settings
            .preferences
            .editing
            .enabled(EditingOption::AutoCloseDelimiters);
        let Some(tab) = self.active_text_mut() else {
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
                KeyCode::Backspace if auto_close && indentation != Indentation::Plain => {
                    buffer.backspace_code();
                }
                KeyCode::Char(character)
                    if !character.is_control() && indentation != Indentation::Plain =>
                {
                    buffer.type_code_character(character, indentation, auto_close);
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
                            .is_some_and(|row| row.depth() > entry.depth())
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

    fn search_key(&mut self, key: KeyEvent, screen: &Screen) {
        if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Esc => return self.search_action(SearchAction::Close),
                KeyCode::Tab => return self.search_action(SearchAction::Mode),
                KeyCode::Enter => return self.open_search_match(self.search.selected),
                KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                    self.search.select(scroll_index(
                        self.search.selected,
                        key.code,
                        screen.search_results.height,
                    ));
                    return;
                }
                _ => {}
            }
        }
        if key.modifiers == KeyModifiers::ALT
            && let KeyCode::Char(character) = key.code
        {
            let action = match character.to_ascii_lowercase() {
                'c' => Some(SearchAction::MatchCase),
                'w' => Some(SearchAction::WholeWord),
                'r' => Some(SearchAction::Regex),
                _ => None,
            };
            if let Some(action) = action {
                if self.search.options.mode == SearchMode::Paths
                    && action != SearchAction::MatchCase
                {
                    return;
                }
                return self.search_action(action);
            }
        }
        edit_text(&mut self.search.input, key, None);
    }

    /// Pastes text into the focused editable control.
    pub(super) fn paste(&mut self, text: &str) {
        self.selecting_text = false;
        let editing_source =
            self.git.comparison.is_none() && !self.editor_is_preview(self.editor_side);
        let searching = self.search_focused();
        match &mut self.overlay {
            Overlay::Find(find) => find.input.paste_single_line(text),
            Overlay::OpenPath { input, .. } | Overlay::EntryName { input, .. } => {
                input.paste_single_line(text);
            }
            Overlay::Git(dialog) => {
                if let GitDialog::Branch { input, .. } = dialog.as_mut() {
                    input.paste_single_line(text);
                }
            }
            Overlay::None if searching => self.search.input.paste_single_line(text),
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
                if let Some(tab) = self.active_text_mut() {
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
        let searching = self.search_focused();
        let result = match &mut self.overlay {
            Overlay::Find(find) => action.apply(&mut self.clipboard, &mut find.input, true),
            Overlay::OpenPath { input, .. } | Overlay::EntryName { input, .. } => {
                action.apply(&mut self.clipboard, input, true)
            }
            Overlay::Git(dialog) => match dialog.as_mut() {
                GitDialog::Branch { input, .. } => action.apply(&mut self.clipboard, input, true),
                _ => return,
            },
            Overlay::None if searching => {
                action.apply(&mut self.clipboard, &mut self.search.input, true)
            }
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
                    .and_then(crate::app::Tab::text_mut)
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
        ('p', KeyModifiers::CONTROL) => Some(Command::SearchPaths),
        ('f', KeyModifiers::CONTROL) => Some(Command::FindInDocument),
        ('s', KeyModifiers::CONTROL) => Some(Command::Save),
        ('w', KeyModifiers::CONTROL) => Some(Command::CloseTab),
        ('q', KeyModifiers::CONTROL) => Some(Command::Quit),
        ('o', modifiers) if modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT => {
            Some(Command::OpenFolder)
        }
        ('s', modifiers) if modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT => {
            Some(Command::SaveAll)
        }
        ('f', modifiers) if modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT => {
            Some(Command::SearchText)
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
