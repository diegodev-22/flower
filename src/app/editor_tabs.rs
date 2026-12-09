//! Owns open documents and the editor groups that display them.
//!
//! Both panes share a document and its caches. Their active tabs, previews,
//! and viewport positions can differ. All file writes use the shared document.
//! A tab owns the document; an editor group chooses which tab and view state
//! to display without duplicating its contents.

use std::{
    io,
    path::{Path, PathBuf},
};

use crate::{
    editor::{
        DiskChange, Document, syntax::worker::SyntaxDocument, text::TextBuffer, viewport::Viewport,
    },
    i18n::Message,
    ui::{MarkdownAnchor, MarkdownPreview, Screen},
};

use super::{App, Focus, ImageTab, explorer::relocated_path, file_name, line_markers, reveal};

/// Selects the editor group whose document receives keyboard and mouse input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EditorSide {
    #[default]
    Primary,
    Secondary,
}

impl EditorSide {
    pub(super) fn slot(self) -> usize {
        usize::from(self == Self::Secondary)
    }

    pub(super) fn other(self) -> Self {
        match self {
            Self::Primary => Self::Secondary,
            Self::Secondary => Self::Primary,
        }
    }
}

/// An open file shared by the editor groups.
pub(crate) enum Tab {
    Text(Box<TextTab>),
    Image(Box<ImageTab>),
}

/// Owns editable text and the caches that depend on its contents.
pub(crate) struct TextTab {
    pub(crate) document: Document,
    pub(crate) syntax: SyntaxDocument,
    pub(crate) line_markers: line_markers::DocumentMarkers,
    /// The second viewport is used only when both groups show this document.
    pub(crate) views: [EditorView; 2],
}

impl Tab {
    pub(super) fn open(path: PathBuf) -> io::Result<Self> {
        if crate::editor::image::supports_path(&path) {
            return Ok(Self::Image(Box::new(ImageTab::open(path)?)));
        }
        Ok(Self::Text(Box::new(TextTab {
            document: Document::open(path)?,
            syntax: SyntaxDocument::default(),
            line_markers: line_markers::DocumentMarkers::default(),
            views: Default::default(),
        })))
    }

    /// Returns the canonical filesystem path, independent of the editor view.
    pub(crate) fn path(&self) -> &Path {
        match self {
            Self::Text(tab) => &tab.document.path,
            Self::Image(tab) => &tab.path,
        }
    }

    pub(crate) fn text(&self) -> Option<&TextTab> {
        match self {
            Self::Text(tab) => Some(tab),
            Self::Image(_) => None,
        }
    }

    pub(crate) fn text_mut(&mut self) -> Option<&mut TextTab> {
        match self {
            Self::Text(tab) => Some(tab),
            Self::Image(_) => None,
        }
    }

    /// Reports whether closing the tab would lose local edits.
    pub(crate) fn is_dirty(&self) -> bool {
        self.text().is_some_and(|tab| tab.document.is_dirty())
    }

    /// Reports whether the document path is supported by Markdown preview.
    pub(super) fn is_markdown(&self) -> bool {
        self.text().is_some()
            && self
                .path()
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    ["md", "markdown", "mdown", "mkd"]
                        .iter()
                        .any(|candidate| extension.eq_ignore_ascii_case(candidate))
                })
    }
}

/// Keeps wrapping geometry and scroll position for one view of a document.
pub(crate) struct EditorView {
    pub(crate) top: usize,
    pub(crate) left: usize,
    pub(crate) reveal_cursor: bool,
    pub(crate) viewport: Viewport,
}

impl Default for EditorView {
    fn default() -> Self {
        Self {
            top: 0,
            left: 0,
            reveal_cursor: true,
            viewport: Viewport::default(),
        }
    }
}

impl EditorView {
    fn markdown_anchor(&self, buffer: &TextBuffer, height: u16) -> MarkdownAnchor {
        let last = self.viewport.row_count.saturating_sub(usize::from(height));
        MarkdownAnchor::at(self.top, last, || self.viewport.row_byte(buffer, self.top))
    }

    /// Moves the viewport to the matching preview position without moving the caret.
    pub(crate) fn follow_markdown(
        &mut self,
        anchor: MarkdownAnchor,
        buffer: &TextBuffer,
        height: u16,
    ) {
        let last = self
            .viewport
            .row_count
            .saturating_sub(usize::from(height).max(1));
        self.top = anchor.resolve(last, |byte| self.viewport.row_at_byte(buffer, byte));
        self.reveal_cursor = false;
    }

    /// Reveals a moved caret without undoing deliberate mouse scrolling.
    pub(crate) fn prepare_view(&mut self, buffer: &TextBuffer, height: usize, width: usize) {
        if !self.reveal_cursor || height == 0 || width == 0 {
            return;
        }
        let (row, column) = buffer.position();
        let (row, column) = self.viewport.caret(row, column);
        self.top = reveal(self.top, row, height);
        self.left = if self.viewport.is_wrapped() {
            0
        } else {
            reveal(self.left, column, width)
        };
        self.reveal_cursor = false;
    }
}

impl App {
    /// Returns the active file's path, or the project root when no file is open.
    pub(crate) fn current_path(&self) -> Option<&Path> {
        self.active_tab().map(Tab::path).or_else(|| {
            self.explorer
                .as_ref()
                .map(|explorer| explorer.root.as_path())
        })
    }

    pub(crate) fn active_tab(&self) -> Option<&Tab> {
        self.active_tab_index()
            .and_then(|index| self.tabs.get(index))
    }

    pub(crate) fn active_text(&self) -> Option<&TextTab> {
        self.active_tab()?.text()
    }

    /// Returns only the active text file's name when Discord file sharing is enabled.
    #[cfg(windows)]
    pub(crate) fn discord_file_name(&self) -> Option<&std::ffi::OsStr> {
        let preferences = self.settings.preferences;
        if !preferences.discord_presence
            || !preferences.discord_file_name
            || self.git.comparison.is_some()
            || self.editor_is_preview(self.editor_side)
        {
            return None;
        }
        self.active_text()?.document.path.file_name()
    }

    pub(crate) fn active_text_mut(&mut self) -> Option<&mut TextTab> {
        let index = self.active_tab_index()?;
        self.tabs.get_mut(index)?.text_mut()
    }

    pub(crate) fn active_tab_index(&self) -> Option<usize> {
        self.editor_tab_index(self.editor_side)
    }

    pub(crate) fn editor_tab_index(&self, side: EditorSide) -> Option<usize> {
        match side {
            EditorSide::Primary => self.active,
            EditorSide::Secondary => self.split_active,
        }
    }

    /// Reports whether the selected document supports a Markdown preview.
    pub(crate) fn active_is_markdown(&self) -> bool {
        self.active_tab().is_some_and(Tab::is_markdown)
    }

    /// Recognizes the active file's programming language by its path.
    pub(super) fn active_language(&self) -> Option<crate::lsp::Language> {
        self.active_text()
            .and_then(|tab| crate::lsp::Language::for_path(&tab.document.path))
    }

    /// Reports whether an editor group shows rendered Markdown instead of source.
    pub(crate) fn editor_is_preview(&self, side: EditorSide) -> bool {
        self.previews[side.slot()].is_some()
    }

    /// Finds the editable group when both sides display the same Markdown file.
    pub(crate) fn markdown_source(&self, preview: EditorSide) -> Option<EditorSide> {
        let source = preview.other();
        let index = self.editor_tab_index(preview)?;
        (self.editor_is_preview(preview)
            && !self.editor_is_preview(source)
            && self.editor_tab_index(source) == Some(index))
        .then_some(source)
    }

    /// Captures the top of the source after wrapping and cursor reveal.
    pub(crate) fn markdown_source_anchor(
        &self,
        side: EditorSide,
        height: u16,
    ) -> Option<MarkdownAnchor> {
        let tab = self.tabs.get(self.editor_tab_index(side)?)?.text()?;
        Some(tab.views[self.editor_view_slot(side)].markdown_anchor(&tab.document.buffer, height))
    }

    /// Scrolls a Markdown preview and moves its visible source viewport with it.
    pub(super) fn scroll_markdown(
        &mut self,
        side: EditorSide,
        screen: &Screen,
        position: impl FnOnce(usize) -> usize,
    ) {
        let Some(last) = screen.editor_view(side).and_then(|view| view.preview_last) else {
            return;
        };
        let source = self.markdown_source(side).and_then(|side| {
            let view = screen.editor_view(side)?;
            if view.text.is_empty() {
                return None;
            }
            Some((
                self.editor_tab_index(side)?,
                self.editor_view_slot(side),
                view.text.height,
            ))
        });
        let Some(preview) = &mut self.previews[side.slot()] else {
            return;
        };
        let top = position(preview.top).min(last);
        if top == preview.top {
            return;
        }
        preview.top = top;
        if let Some((index, slot, height)) = source {
            let Some(tab) = self.tabs[index].text_mut() else {
                return;
            };
            let buffer = &tab.document.buffer;
            let view = &mut tab.views[slot];
            view.follow_markdown(preview.anchor(last), buffer, height);
            preview.acknowledge_source(view.markdown_anchor(buffer, height));
        }
    }

    /// Borrows the preview and its source document without duplicating the buffer.
    pub(crate) fn markdown_preview(
        &mut self,
        side: EditorSide,
    ) -> Option<(&mut MarkdownPreview, &TextBuffer)> {
        let index = self.editor_tab_index(side)?;
        Some((
            self.previews[side.slot()].as_mut()?,
            &self.tabs.get(index)?.text()?.document.buffer,
        ))
    }

    fn set_editor_tab(&mut self, side: EditorSide, index: usize) {
        self.previews[side.slot()] = None;
        match side {
            EditorSide::Primary => self.active = Some(index),
            EditorSide::Secondary => self.split_active = Some(index),
        }
    }

    pub(super) fn preview_markdown(&mut self, beside: bool) {
        let side = self.editor_side;
        let Some(index) = self
            .active_tab_index()
            .filter(|_| self.active_is_markdown())
        else {
            self.set_status(Some(Message::new("status-preview-markdown-only")));
            return;
        };
        self.focus = Focus::Editor;
        self.selecting_text = false;
        self.status = None;
        if beside {
            self.previews[side.slot()] = None;
            let other = side.other();
            if self.editor_tab_index(other) != Some(index) || !self.editor_is_preview(other) {
                self.set_editor_tab(other, index);
                self.previews[other.slot()] = Some(MarkdownPreview::default());
            }
        } else {
            let preview = &mut self.previews[side.slot()];
            *preview = preview.is_none().then(MarkdownPreview::default);
        }
    }

    /// Uses a separate wrap cache when the same document is visible at two widths.
    pub(crate) fn editor_view_slot(&self, side: EditorSide) -> usize {
        usize::from(side == EditorSide::Secondary && self.split_active == self.active)
    }

    pub(crate) fn focus_editor_side(&mut self, side: EditorSide) {
        self.editor_side = if self.split_active.is_some() {
            side
        } else {
            EditorSide::Primary
        };
    }

    pub(crate) fn reveal_editor_cursors(&mut self) {
        for side in [EditorSide::Primary, EditorSide::Secondary] {
            if let Some(index) = self.editor_tab_index(side) {
                let slot = self.editor_view_slot(side);
                if let Some(tab) = self.tabs[index].text_mut() {
                    tab.views[slot].reveal_cursor = true;
                }
            }
        }
    }

    /// Applies syntax progress and schedules the next visible file, if needed.
    pub(crate) fn update_syntax(&mut self, allow_edits: bool, terminal_height: u16) -> bool {
        let mut redraw = false;
        if let Some(result) = self.syntax_worker.poll()
            && let Some(tab) = self
                .tabs
                .iter_mut()
                .filter_map(Tab::text_mut)
                .find(|tab| result.belongs_to(&tab.syntax))
        {
            redraw = tab.syntax.accept(&mut tab.document.buffer, result);
        }
        let focused = self.active_tab_index();
        if let Some(tab) = focused.and_then(|index| self.tabs[index].text()) {
            self.syntax_worker.prioritize(&tab.syntax);
        }
        if !self.syntax_worker.busy() {
            let other = match self.editor_side {
                EditorSide::Primary => self.split_active,
                EditorSide::Secondary => self.active,
            };
            for index in focused
                .into_iter()
                .chain(other.filter(|&index| Some(index) != focused))
            {
                let Some(tab) = self.tabs[index].text_mut() else {
                    continue;
                };
                if self.syntax_worker.submit(
                    &tab.document.path,
                    &mut tab.document.buffer,
                    &mut tab.syntax,
                    allow_edits,
                    terminal_height,
                ) {
                    if self.syntax_worker.busy() {
                        break;
                    }
                    redraw = true;
                }
            }
        }
        redraw
    }

    /// Reports whether the event loop needs to poll the syntax worker.
    pub(crate) fn syntax_busy(&self) -> bool {
        self.syntax_worker.busy()
    }

    pub(super) fn refresh_active(&mut self) {
        let Some(tab) = self.active_text_mut() else {
            return;
        };
        let already_conflicted = tab.document.disk_conflict;
        match tab.document.refresh() {
            DiskChange::Reloaded => {
                for view in &mut tab.views {
                    view.viewport = Viewport::default();
                    view.reveal_cursor = true;
                }
                tab.syntax = SyntaxDocument::default();
                tab.line_markers = line_markers::DocumentMarkers::default();
                // Reloads start a new buffer at revision zero.
                let index = self.active_tab_index();
                for side in [EditorSide::Primary, EditorSide::Secondary] {
                    if self.editor_tab_index(side) == index
                        && let Some(preview) = &mut self.previews[side.slot()]
                    {
                        preview.invalidate();
                    }
                }
                self.selecting_text = false;
                self.dismiss_completion();
                self.reload_document_find();
                self.set_status(Some(Message::new("status-reloaded")));
            }
            DiskChange::Conflict if !already_conflicted => {
                self.set_status(Some(Message::new("status-disk-conflict")));
            }
            _ => {}
        }
    }

    /// Selects an existing tab and checks for changes made while it was hidden.
    pub(super) fn activate(&mut self, index: usize) {
        self.git.close_comparison();
        if self.active_tab_index() != Some(index) {
            self.status = None;
        }
        self.set_editor_tab(self.editor_side, index);
        self.focus = Focus::Editor;
        let slot = self.editor_view_slot(self.editor_side);
        if let Some(tab) = self.tabs[index].text_mut() {
            tab.document.buffer.break_typing();
            tab.views[slot].reveal_cursor = true;
        }
        if let Tab::Image(tab) = &mut self.tabs[index] {
            tab.refresh();
        }
        self.refresh_active();
        self.refresh_source_control(false);
    }

    /// Selects an adjacent tab in the focused group, wrapping at either end.
    pub(super) fn cycle_tab(&mut self, forward: bool) {
        if let Some(index) = self.active_tab_index() {
            let count = self.tabs.len();
            let next = if forward {
                (index + 1) % count
            } else {
                (index + count - 1) % count
            };
            self.activate(next);
        }
    }

    pub(super) fn toggle_editor_split(&mut self) {
        if self.split_active.is_some() {
            self.split_active = None;
            self.previews[EditorSide::Secondary.slot()] = None;
            self.editor_side = EditorSide::Primary;
            self.editor_split_width = None;
        } else if let Some(index) = self.active_tab_index() {
            self.set_editor_tab(EditorSide::Secondary, index);
            self.editor_side = EditorSide::Secondary;
        }
        self.focus = Focus::Editor;
    }

    /// Clears every editor group and its documents without refreshing workspace state.
    pub(super) fn reset_tabs(&mut self) {
        self.dismiss_completion();
        self.git.close_comparison();
        self.tabs.clear();
        self.active = None;
        self.split_active = None;
        self.previews = Default::default();
        self.editor_side = EditorSide::Primary;
        self.editor_split_width = None;
        self.selecting_text = false;
        self.scroll_drag = None;
        self.status = None;
    }

    /// Keeps the active document when closing a background tab. If the active
    /// tab closes, selects its right neighbor, or the last remaining tab.
    pub(super) fn close_tab(&mut self, index: usize) {
        let was_active = self.active_tab_index() == Some(index);
        for side in [EditorSide::Primary, EditorSide::Secondary] {
            if self.editor_tab_index(side) == Some(index) {
                self.previews[side.slot()] = None;
            }
        }
        self.tabs.remove(index);
        let next_index = (!self.tabs.is_empty()).then(|| index.min(self.tabs.len() - 1));
        let adjust = |active: Option<usize>| {
            active.map(|active| {
                if active < index {
                    active
                } else if active == index {
                    next_index.unwrap_or_default()
                } else {
                    active - 1
                }
            })
        };
        self.active = adjust(self.active).filter(|_| !self.tabs.is_empty());
        self.split_active = adjust(self.split_active).filter(|_| !self.tabs.is_empty());
        if self.split_active.is_none() {
            self.editor_side = EditorSide::Primary;
        }
        if was_active {
            if let Some(index) = self.active_tab_index() {
                self.activate(index);
            } else {
                self.clear_active_tab();
            }
        } else {
            self.refresh_source_control(false);
        }
    }

    pub(super) fn clear_active_tab(&mut self) {
        self.active = None;
        self.split_active = None;
        self.previews = Default::default();
        self.editor_side = EditorSide::Primary;
        self.editor_split_width = None;
        self.status = None;
        self.focus = if self.explorer.is_some() && self.explorer_available() {
            Focus::Explorer
        } else {
            Focus::Editor
        };
        self.refresh_source_control(false);
    }

    /// Keeps open buffers and their edits attached to a renamed file or folder.
    pub(super) fn relocate_open_tabs(&mut self, from: &Path, to: &Path) {
        self.dismiss_completion();
        for tab in &mut self.tabs {
            if let Some(path) = relocated_path(tab.path(), from, to) {
                match tab {
                    Tab::Text(tab) => {
                        tab.document.path = path;
                        tab.syntax = SyntaxDocument::default();
                        tab.line_markers = line_markers::DocumentMarkers::default();
                    }
                    Tab::Image(tab) => {
                        tab.path = path;
                        tab.refresh();
                    }
                }
            }
        }
        for side in [EditorSide::Primary, EditorSide::Secondary] {
            if let Some(index) = self.editor_tab_index(side)
                && !self.tabs[index].is_markdown()
            {
                self.previews[side.slot()] = None;
            }
        }
    }

    /// Reuses a tab for an already open canonical path to keep edits together.
    pub(super) fn open_file(&mut self, path: PathBuf) -> io::Result<()> {
        if let Some(index) = self.tabs.iter().position(|tab| tab.path() == path) {
            self.activate(index);
        } else {
            let tab = Tab::open(path)?;
            self.git.close_comparison();
            self.tabs.push(tab);
            let index = self.tabs.len() - 1;
            self.set_editor_tab(self.editor_side, index);
            self.focus = Focus::Editor;
            self.status = None;
            self.refresh_source_control(false);
        }
        Ok(())
    }

    pub(super) fn save_active(&mut self) {
        if matches!(self.active_tab(), Some(Tab::Image(_))) {
            self.set_status(Some(Message::new("status-image-read-only")));
            return;
        }
        let message = match self.active_text_mut() {
            None => Message::new("status-no-active-file"),
            Some(tab) if !tab.document.is_dirty() => Message::new("status-no-changes"),
            Some(tab) => match tab.document.save() {
                Ok(()) => Message::new("status-file-saved"),
                Err(error) => Message::error("status-save-error", error),
            },
        };
        self.set_status(Some(message));
    }

    /// Saves independent buffers even if one file has an error or conflict.
    pub(super) fn save_all(&mut self) {
        let mut saved = 0;
        let mut failed = 0;
        let mut first_failure = String::new();
        for tab in self
            .tabs
            .iter_mut()
            .filter_map(Tab::text_mut)
            .filter(|tab| tab.document.is_dirty())
        {
            match tab.document.save() {
                Ok(()) => saved += 1,
                Err(error) => {
                    if failed == 0 {
                        first_failure = format!("{}: {error}", file_name(&tab.document.path));
                    }
                    failed += 1;
                }
            }
        }
        self.set_status(Some(if failed > 0 {
            Message::new("status-save-all-error")
                .with("saved", saved)
                .with("failed", failed)
                .with("detail", first_failure)
        } else if saved > 0 {
            Message::new("status-save-all").with("saved", saved)
        } else {
            Message::new("status-no-changes")
        }));
    }
}
