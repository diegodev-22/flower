//! Defines the menu bar and the in-app keyboard reference.
//!
//! The File menu and keyboard reference share command metadata so they use
//! the same labels and displayed key combinations.

use crate::i18n::Language;

use super::Command;

/// A top-level menu accessible by mouse or keyboard.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    File,
    Settings,
}

/// An action available from a menu, independent of how it was selected.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuItem {
    File(Command),
    General,
    Shortcuts,
    Editing,
}

const FILE_ITEMS: [MenuItem; 7] = [
    MenuItem::File(Command::OpenFolder),
    MenuItem::File(Command::OpenFile),
    MenuItem::File(Command::Save),
    MenuItem::File(Command::SaveAll),
    MenuItem::File(Command::CloseTab),
    MenuItem::File(Command::CloseAllTabs),
    MenuItem::File(Command::Quit),
];

impl Menu {
    pub(crate) const ALL: [Self; 2] = [Self::File, Self::Settings];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::File => "menu-file",
            Self::Settings => "menu-settings",
        }
    }

    pub(crate) fn items(self) -> &'static [MenuItem] {
        match self {
            Self::File => &FILE_ITEMS,
            Self::Settings => &[MenuItem::General, MenuItem::Shortcuts, MenuItem::Editing],
        }
    }

    pub(super) fn other(self) -> Self {
        match self {
            Self::File => Self::Settings,
            Self::Settings => Self::File,
        }
    }
}

impl MenuItem {
    /// Returns the translation ID and displayed shortcut, if assigned.
    pub(crate) fn details(self) -> (&'static str, &'static str) {
        match self {
            Self::File(command) => command.details(),
            Self::General => ("settings-general", ""),
            Self::Shortcuts => ("settings-shortcuts", ""),
            Self::Editing => ("settings-editing", ""),
        }
    }
}

/// One heading or binding in the scrollable keyboard reference.
pub(crate) enum ShortcutRow {
    Heading(&'static str),
    Binding {
        action: &'static str,
        keys: &'static str,
    },
}

/// The keyboard reference in section and display order.
pub(crate) fn shortcuts(language: Language) -> impl Iterator<Item = ShortcutRow> {
    shortcut_section(
        "shortcuts-section-interface",
        [
            ("shortcut-menu", "F10"),
            ("shortcut-menu-switch", "← / →"),
            ("shortcut-menu-select", "↑ / ↓"),
            ("shortcut-confirm", "Enter"),
            ("shortcut-cancel", "Esc"),
            (
                "shortcut-discard",
                match language {
                    Language::English => "Y",
                    Language::Spanish => "S",
                },
            ),
            ("shortcut-refresh", "F5"),
            ("shortcut-focus", "F6"),
        ],
    )
    .chain(shortcut_section(
        "shortcuts-section-files",
        FILE_ITEMS
            .into_iter()
            .map(MenuItem::details)
            .chain([("shortcut-tab-prev", "F7"), ("shortcut-tab-next", "F8")]),
    ))
    .chain(shortcut_section(
        "shortcuts-section-explorer",
        [
            ("shortcut-explorer-select", "↑ / ↓"),
            ("shortcut-explorer-toggle", "← / →"),
            ("shortcut-explorer-open", "Enter"),
        ],
    ))
    .chain(shortcut_section(
        "shortcuts-section-editor",
        [
            ("shortcut-arrows", "← / → / ↑ / ↓"),
            ("shortcut-line-edges", "Home / End"),
            ("shortcut-file-edges", "Ctrl+Home / End"),
            ("shortcut-page", "Page Up / Down"),
            ("shortcut-word", "Ctrl+← / →"),
            ("shortcut-paragraph", "Ctrl+↑ / ↓"),
            ("shortcut-select-all", "Ctrl+A"),
            ("shortcut-select-extend", "Shift+← / → / ↑ / ↓"),
            ("shortcut-select-word", "Ctrl+Shift+← / →"),
            ("shortcut-select-line", "Ctrl+Shift+↑ / ↓"),
            ("shortcut-copy", "Ctrl+C"),
            ("shortcut-cut", "Ctrl+X"),
            ("shortcut-paste", "Ctrl+V"),
            ("shortcut-undo", "Ctrl+Z"),
            ("shortcut-redo", "Ctrl+Y / Ctrl+Shift+Z"),
            ("shortcut-delete", "Backspace / Delete"),
            ("shortcut-delete-word", "Ctrl+Backspace / Delete"),
            ("shortcut-indent", "Tab"),
            ("shortcut-newline", "Enter"),
        ],
    ))
}

fn shortcut_section(
    heading: &'static str,
    bindings: impl IntoIterator<Item = (&'static str, &'static str)>,
) -> impl Iterator<Item = ShortcutRow> {
    std::iter::once(ShortcutRow::Heading(heading)).chain(
        bindings
            .into_iter()
            .map(|(action, keys)| ShortcutRow::Binding { action, keys }),
    )
}

/// Counts headings and bindings independently of the terminal height.
pub(crate) fn shortcut_count() -> usize {
    shortcuts(Language::English).count()
}
