//! Tracks the editable choices and keyboard focus in the General dialog.
//!
//! The draft is applied only when the user confirms the dialog.

use crate::{
    i18n::Language,
    settings::{BorderColor, Preferences},
};

/// The fields that accept input. The terminal theme is the only theme for now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GeneralField {
    Language,
    BorderColor,
}

impl GeneralField {
    pub(crate) const ALL: [Self; 2] = [Self::Language, Self::BorderColor];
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
