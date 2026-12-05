//! Defines the editor toggles and their stable configuration file names.
//!
//! All toggles default to on to preserve the behavior of existing installations.
//! Each option can be loaded and saved independently of the other editor
//! preferences.

/// A boolean preference shown in the Editing dialog.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditingOption {
    WrapLines,
    LineNumbers,
    IndentGuides,
    AutoCloseDelimiters,
}

impl EditingOption {
    /// Options in the order in which the dialog displays them.
    pub(crate) const ALL: [Self; 4] = [
        Self::WrapLines,
        Self::LineNumbers,
        Self::IndentGuides,
        Self::AutoCloseDelimiters,
    ];

    /// Returns the configuration file name for this option.
    pub(super) fn file_name(self) -> &'static str {
        match self {
            Self::WrapLines => "wrap-lines",
            Self::LineNumbers => "line-numbers",
            Self::IndentGuides => "indent-guides",
            Self::AutoCloseDelimiters => "auto-close-delimiters",
        }
    }
}

/// A copyable snapshot of the Editing dialog's boolean choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EditingPreferences {
    enabled: [bool; EditingOption::ALL.len()],
}

impl Default for EditingPreferences {
    fn default() -> Self {
        Self {
            enabled: [true; EditingOption::ALL.len()],
        }
    }
}

impl EditingPreferences {
    /// Returns whether the option is enabled in this snapshot.
    pub(crate) fn enabled(self, option: EditingOption) -> bool {
        self.enabled[option as usize]
    }

    /// Flips an option in memory without writing to disk.
    pub(crate) fn toggle(&mut self, option: EditingOption) {
        self.enabled[option as usize] = !self.enabled(option);
    }

    /// Records a loaded or successfully saved option value.
    pub(super) fn set(&mut self, option: EditingOption, enabled: bool) {
        self.enabled[option as usize] = enabled;
    }
}
