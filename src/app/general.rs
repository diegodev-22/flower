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
    /// Commits the General draft and passes any terminal profile change to the host.
    pub(super) fn apply_general(&mut self) {
        let Overlay::General(draft) = &self.overlay else {
            return;
        };
        #[cfg(windows)]
        {
            self.terminal_transparency_request = match draft.transparency {
                Some(TransparencyDraft::Prepare(true)) => Some(TransparencyUpdate::PrepareProfile),
                Some(TransparencyDraft::Slider { initial, current }) if initial != current => {
                    Some(TransparencyUpdate::SetPercent(current))
                }
                _ => None,
            };
        }
        self.apply_preferences(draft.preferences);
    }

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
    #[cfg(windows)]
    TerminalTransparency,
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
        #[cfg(windows)]
        Self::TerminalTransparency,
    ];
}

/// The control available for the current Windows Terminal tab.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TransparencyDraft {
    Prepare(bool),
    ProfileReady,
    Slider { initial: u8, current: u8 },
}

/// A confirmed change to Flower's Windows Terminal profile.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TransparencyUpdate {
    PrepareProfile,
    SetPercent(u8),
}

/// A snapshot of the pending preferences and the field targeted by arrow keys.
pub(crate) struct General {
    pub(crate) preferences: Preferences,
    pub(crate) field: GeneralField,
    #[cfg(windows)]
    pub(crate) transparency: Option<TransparencyDraft>,
}

impl General {
    pub(super) fn new(preferences: Preferences) -> Self {
        Self {
            preferences,
            field: GeneralField::Language,
            #[cfg(windows)]
            transparency: None,
        }
    }

    /// Includes the profile setup or slider only when it can be used in this tab.
    pub(crate) fn fields(&self) -> &'static [GeneralField] {
        let fields = GeneralField::ALL;
        #[cfg(windows)]
        if matches!(
            self.transparency,
            None | Some(TransparencyDraft::ProfileReady)
        ) {
            return &fields[..fields.len() - 1];
        }
        fields
    }

    pub(super) fn switch_field(&mut self, forward: bool) {
        self.field = cycle(self.fields(), self.field, forward);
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
            #[cfg(windows)]
            GeneralField::TerminalTransparency => match &mut self.transparency {
                Some(TransparencyDraft::Prepare(prepare)) => *prepare = !*prepare,
                Some(TransparencyDraft::Slider { current, .. }) => {
                    *current = if forward {
                        (*current + 1).min(100)
                    } else {
                        current.saturating_sub(1)
                    };
                }
                _ => {}
            },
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
