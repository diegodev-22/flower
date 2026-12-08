//! Defines and dispatches the menu bar and the in-app keyboard reference.
//!
//! The File menu and keyboard reference share command metadata so they use
//! the same labels and displayed key combinations.
//! The reference is an ordered list of headings and bindings; it is separate
//! from input routing and does not define the keys the app accepts.

use crate::i18n::Language;

use super::{App, Command, ConsoleAction, Editing, General, GitAction, Overlay};

impl App {
    /// Opens the requested menu, or closes it if it is already open.
    pub(super) fn toggle_menu(&mut self, target: Menu) {
        self.touch_menu(std::time::Instant::now());
        self.overlay = if matches!(self.overlay, Overlay::Menu { menu, .. } if menu == target) {
            Overlay::None
        } else {
            Overlay::Menu {
                menu: target,
                selected: 0,
            }
        };
    }

    /// Dispatches a selected item through the same actions as direct shortcuts.
    pub(super) fn choose_menu_item(&mut self, item: MenuItem) {
        match item {
            MenuItem::File(command) => self.command(command),
            MenuItem::General => {
                self.sync_preferences(true);
                self.overlay = Overlay::General(General::new(self.settings.preferences));
            }
            MenuItem::Shortcuts => self.overlay = Overlay::Shortcuts { top: 0 },
            MenuItem::Editing => {
                self.sync_preferences(true);
                self.overlay = Overlay::Editing(Editing::new(self.settings.preferences));
            }
            MenuItem::Terminal(action) => self.console_action(action),
            MenuItem::Git(action) => self.git_action(action),
        }
    }
}

/// A top-level menu accessible by mouse or keyboard.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    File,
    Settings,
    Terminal,
    Git,
}

/// An action available from a menu, independent of how it was selected.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuItem {
    File(Command),
    General,
    Shortcuts,
    Editing,
    Terminal(ConsoleAction),
    Git(GitAction),
}

const FILE_ITEMS: [MenuItem; 9] = [
    MenuItem::File(Command::OpenFolder),
    MenuItem::File(Command::OpenFile),
    MenuItem::File(Command::Save),
    MenuItem::File(Command::SaveAll),
    MenuItem::File(Command::MarkdownPreview),
    MenuItem::File(Command::MarkdownPreviewToSide),
    MenuItem::File(Command::CloseTab),
    MenuItem::File(Command::CloseAllTabs),
    MenuItem::File(Command::Quit),
];

impl Menu {
    pub(crate) const ALL: [Self; 4] = [Self::File, Self::Settings, Self::Terminal, Self::Git];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::File => "menu-file",
            Self::Settings => "menu-settings",
            Self::Terminal => "terminal-title",
            Self::Git => "git-menu",
        }
    }

    pub(crate) fn items(self) -> &'static [MenuItem] {
        match self {
            Self::File => &FILE_ITEMS,
            Self::Settings => &[MenuItem::General, MenuItem::Shortcuts, MenuItem::Editing],
            Self::Terminal => &[
                MenuItem::Terminal(ConsoleAction::New),
                MenuItem::Terminal(ConsoleAction::Split),
                MenuItem::Terminal(ConsoleAction::Toggle),
                MenuItem::Terminal(ConsoleAction::CloseAll),
            ],
            Self::Git => &[
                MenuItem::Git(GitAction::Toggle),
                MenuItem::Git(GitAction::GithubAccount),
                MenuItem::Git(GitAction::GithubLogin),
                MenuItem::Git(GitAction::GithubCredentials),
                MenuItem::Git(GitAction::GithubRepo),
                MenuItem::Git(GitAction::GithubPullRequests),
                MenuItem::Git(GitAction::GithubNewPullRequest),
                MenuItem::Git(GitAction::Refresh),
                MenuItem::Git(GitAction::StageAll),
                MenuItem::Git(GitAction::UnstageAll),
                MenuItem::Git(GitAction::CreateBranch),
                MenuItem::Git(GitAction::SwitchBranch),
                MenuItem::Git(GitAction::Publish),
                MenuItem::Git(GitAction::Push),
                MenuItem::Git(GitAction::Pull),
                MenuItem::Git(GitAction::Fetch),
                MenuItem::Git(GitAction::Sync),
                MenuItem::Git(GitAction::Output),
            ],
        }
    }

    pub(super) fn adjacent(self, forward: bool) -> Self {
        let index = Self::ALL.iter().position(|&menu| menu == self).unwrap_or(0);
        Self::ALL[(index + if forward { 1 } else { Self::ALL.len() - 1 }) % Self::ALL.len()]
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
            Self::Terminal(ConsoleAction::Toggle) => (ConsoleAction::Toggle.label(), "Ctrl+`"),
            Self::Terminal(action) => (action.label(), ""),
            Self::Git(action) => (action.label(), ""),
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
            ("terminal-toggle", "Ctrl+`"),
            ("terminal-paste", "Ctrl+Shift+V"),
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
            Command::SearchPaths.details(),
            Command::SearchText.details(),
            ("shortcut-search-mode", "Tab"),
            ("shortcut-search-case", "Alt+C"),
            ("shortcut-search-whole-word", "Alt+W"),
            ("shortcut-search-regex", "Alt+R"),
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
            ("shortcut-overwrite-mode", "Insert"),
            ("shortcut-completion", "Ctrl+Space / F4"),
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
