//! Defines and dispatches the workbench menus.

use super::run::RunAction;
use super::{App, Command, ConsoleAction, Editing, General, GitAction, Overlay, ShortcutEditor};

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
            MenuItem::Shortcuts => {
                self.sync_preferences(true);
                self.overlay = Overlay::Shortcuts(ShortcutEditor::default());
            }
            MenuItem::Editing => {
                self.sync_preferences(true);
                self.overlay = Overlay::Editing(Editing::new(self.settings.preferences));
            }
            MenuItem::Terminal(action) => self.console_action(action),
            MenuItem::Run(action) => self.run_action(action),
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
    Run,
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
    Run(RunAction),
    Git(GitAction),
}

const FILE_ITEMS: [MenuItem; 10] = [
    MenuItem::File(Command::OpenFolder),
    MenuItem::File(Command::OpenFile),
    MenuItem::File(Command::Save),
    MenuItem::File(Command::SaveAll),
    MenuItem::File(Command::FindInDocument),
    MenuItem::File(Command::MarkdownPreview),
    MenuItem::File(Command::MarkdownPreviewToSide),
    MenuItem::File(Command::CloseTab),
    MenuItem::File(Command::CloseAllTabs),
    MenuItem::File(Command::Quit),
];

impl Menu {
    pub(crate) const ALL: [Self; 5] = [
        Self::File,
        Self::Settings,
        Self::Terminal,
        Self::Git,
        Self::Run,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::File => "menu-file",
            Self::Settings => "menu-settings",
            Self::Terminal => "terminal-title",
            Self::Run => "run-menu",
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
            Self::Run => &[
                MenuItem::Run(RunAction::File),
                MenuItem::Run(RunAction::Project),
                MenuItem::Run(RunAction::Build),
                MenuItem::Run(RunAction::Test),
                MenuItem::Run(RunAction::Rerun),
                MenuItem::Run(RunAction::Stop),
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
    /// Returns the translation ID, also used to look up editable shortcuts.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::File(command) => command.label(),
            Self::General => "settings-general",
            Self::Shortcuts => "settings-shortcuts",
            Self::Editing => "settings-editing",
            Self::Terminal(action) => action.label(),
            Self::Run(action) => action.label(),
            Self::Git(action) => action.label(),
        }
    }
}
