//! Tracks preference drafts and applies changes from the settings dialogs.
//!
//! The draft is applied only when the user confirms the dialog.
//! Keyboard and mouse actions operate on the same draft so cancelling a
//! dialog discards changes regardless of how they were made.

use std::time::Instant;

use crate::{
    i18n::{Language, Message},
    settings::{BorderColor, EditingOption, ExplorerSide, Preferences, Theme},
};

use super::{App, Focus, Overlay, SearchAction, Tab};

impl App {
    /// Adopts settings saved by another instance and rebases any open dialog.
    pub(crate) fn sync_preferences(&mut self, force: bool) -> bool {
        let previous = self.settings.preferences;
        let shortcuts_changed = self.settings.sync_preferences(force);
        let current = self.settings.preferences;
        if current == previous {
            return shortcuts_changed;
        }
        match &mut self.overlay {
            Overlay::General(draft) => {
                draft.preferences = draft.preferences.rebase(previous, current)
            }
            Overlay::Editing(draft) => {
                draft.preferences = draft.preferences.rebase(previous, current)
            }
            _ => {}
        }
        self.update_preference_layout(previous);
        true
    }

    /// Applies the preferences and reports whether they could be persisted.
    pub(super) fn apply_preferences(&mut self, preferences: Preferences) {
        let previous = self.settings.preferences;
        let message = match self.settings.apply(preferences) {
            Ok(()) => Message::new("status-settings-saved"),
            Err(error) => Message::error("status-settings-not-saved", error),
        };
        self.update_preference_layout(previous);
        self.set_status(Some(message));
        self.overlay = Overlay::None;
    }

    /// Invalidates geometry tied to the old layout and reveals carets in reflowed views.
    ///
    /// Wrapping and gutter changes can move the caret's visual position, so
    /// affected views reveal their carets using the new layout.
    fn update_preference_layout(&mut self, previous: Preferences) {
        let current = self.settings.preferences;
        if previous.explorer_side != current.explorer_side
            || previous.hide_explorer != current.hide_explorer
        {
            self.scroll_drag = None;
            if current.hide_explorer && !previous.hide_explorer {
                if self.search.open {
                    let focus = self.focus;
                    self.search_action(SearchAction::Close);
                    self.focus = focus;
                }
                if matches!(self.focus, Focus::Explorer | Focus::Git) {
                    self.focus = Focus::Editor;
                }
            }
            self.reveal_editor_cursors();
        }
        if previous.hide_explorer != current.hide_explorer {
            self.change_sidebar_visibility(Instant::now());
        }
        if previous.auto_hide_menu != current.auto_hide_menu {
            self.touch_menu(Instant::now());
            self.reveal_editor_cursors();
        }
        if [EditingOption::WrapLines, EditingOption::LineNumbers]
            .into_iter()
            .any(|option| previous.editing.enabled(option) != current.editing.enabled(option))
        {
            for view in self
                .tabs
                .iter_mut()
                .filter_map(Tab::text_mut)
                .flat_map(|tab| &mut tab.views)
            {
                view.reveal_cursor = true;
            }
        }
    }
}

/// The Editing dialog's unconfirmed preferences and focused selector.
pub(crate) struct Editing {
    pub(crate) preferences: Preferences,
    pub(crate) field: EditingOption,
}

impl Editing {
    pub(super) fn new(preferences: Preferences) -> Self {
        Self {
            preferences,
            field: EditingOption::WrapLines,
        }
    }

    pub(super) fn switch_field(&mut self, forward: bool) {
        self.field = cycle(&EditingOption::ALL, self.field, forward);
    }

    pub(super) fn toggle(&mut self) {
        self.preferences.editing.toggle(self.field);
    }
}

/// The editable fields in General, in display and keyboard order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GeneralField {
    Language,
    BorderColor,
    ExplorerSide,
    Theme,
    HideExplorer,
    AutoHideMenu,
    #[cfg(windows)]
    DiscordPresence,
    #[cfg(windows)]
    DiscordFileName,
}

impl GeneralField {
    pub(crate) const ALL: &[Self] = &[
        Self::Language,
        Self::BorderColor,
        Self::ExplorerSide,
        Self::Theme,
        Self::HideExplorer,
        Self::AutoHideMenu,
        #[cfg(windows)]
        Self::DiscordPresence,
        #[cfg(windows)]
        Self::DiscordFileName,
    ];
}

/// A snapshot of the pending preferences and the field targeted by arrow keys.
pub(crate) struct General {
    pub(crate) preferences: Preferences,
    pub(crate) field: GeneralField,
}

impl General {
    pub(super) fn new(preferences: Preferences) -> Self {
        Self {
            preferences,
            field: GeneralField::Language,
        }
    }

    pub(super) fn switch_field(&mut self, forward: bool) {
        self.field = cycle(GeneralField::ALL, self.field, forward);
    }

    /// Selects the next or previous choice and wraps at either end.
    pub(super) fn step(&mut self, forward: bool) {
        match self.field {
            GeneralField::Language => {
                self.preferences.language =
                    cycle(&Language::ALL, self.preferences.language, forward);
            }
            GeneralField::BorderColor => {
                self.preferences.border_color =
                    cycle(&BorderColor::ALL, self.preferences.border_color, forward);
            }
            GeneralField::ExplorerSide => {
                self.preferences.explorer_side =
                    cycle(&ExplorerSide::ALL, self.preferences.explorer_side, forward);
            }
            GeneralField::Theme => {
                self.preferences.theme = cycle(&Theme::ALL, self.preferences.theme, forward);
            }
            GeneralField::HideExplorer => self.preferences.hide_explorer ^= true,
            GeneralField::AutoHideMenu => self.preferences.auto_hide_menu ^= true,
            #[cfg(windows)]
            GeneralField::DiscordPresence => self.preferences.discord_presence ^= true,
            #[cfg(windows)]
            GeneralField::DiscordFileName => self.preferences.discord_file_name ^= true,
        }
    }
}

fn cycle<T: Copy + PartialEq>(choices: &[T], current: T, forward: bool) -> T {
    let index = choices
        .iter()
        .position(|choice| *choice == current)
        .unwrap_or(0);
    let step = if forward { 1 } else { choices.len() - 1 };
    choices[(index + step) % choices.len()]
}
