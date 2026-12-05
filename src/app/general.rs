//! Tracks preference drafts and applies changes from the settings dialogs.
//!
//! The draft is applied only when the user confirms the dialog.
//! Keyboard and mouse actions operate on the same draft so cancelling a
//! dialog discards changes regardless of how they were made.

use crate::{
    i18n::{Language, Message},
    settings::{BorderColor, EditingOption, ExplorerSide, Preferences},
};

use super::{App, Overlay};

impl App {
    /// Applies the preferences and reports whether they could be persisted.
    ///
    /// Wrapping and gutter changes can move the caret's visual position, so
    /// affected views reveal their carets using the new layout.
    pub(super) fn apply_preferences(&mut self, preferences: Preferences) {
        let previous = self.settings.preferences.editing;
        if [EditingOption::WrapLines, EditingOption::LineNumbers]
            .into_iter()
            .any(|option| previous.enabled(option) != preferences.editing.enabled(option))
        {
            for view in self.tabs.iter_mut().flat_map(|tab| &mut tab.views) {
                view.reveal_cursor = true;
            }
        }
        let message = match self.settings.apply(preferences) {
            Ok(()) => Message::new("status-settings-saved"),
            Err(error) => Message::error("status-settings-not-saved", error),
        };
        self.set_status(Some(message));
        self.overlay = Overlay::None;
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

/// The fields that accept input. The terminal theme is the only theme for now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GeneralField {
    Language,
    BorderColor,
    ExplorerSide,
}

impl GeneralField {
    pub(crate) const ALL: [Self; 3] = [Self::Language, Self::BorderColor, Self::ExplorerSide];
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
        self.field = cycle(&GeneralField::ALL, self.field, forward);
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
