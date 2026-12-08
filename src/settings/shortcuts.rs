//! Defines editable key bindings and persists user overrides.
//!
//! Bindings use stable IDs and are unique within any input context they share.
//! The original key carries the action into the existing pane or dialog handler.

use std::{
    collections::BTreeMap,
    fmt,
    fs::File,
    io::{self, Read},
    path::Path,
};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::write_atomically;
use crate::i18n::Language;

const FILE_NAME: &str = "shortcuts.json";

/// A matchable key combination independent of key repeat and lock state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chord(KeyCode, KeyModifiers);

impl Chord {
    pub(crate) fn from_event(key: KeyEvent) -> Self {
        use KeyCode::{BackTab, Char, Null, Tab};
        let shift = KeyModifiers::SHIFT;
        let control = KeyModifiers::CONTROL;
        match (key.code, key.modifiers) {
            (Null, KeyModifiers::NONE) | (Char('@'), KeyModifiers::CONTROL) => {
                Self(Char(' '), control)
            }
            (BackTab, modifiers) => Self(Tab, modifiers | shift),
            (Char(character), modifiers) => Self(Char(character.to_ascii_lowercase()), modifiers),
            (code, modifiers) => Self(code, modifiers),
        }
    }

    fn translate(self, mut key: KeyEvent) -> KeyEvent {
        (key.code, key.modifiers) = (self.0, self.1);
        if self == Self(KeyCode::Tab, KeyModifiers::SHIFT) {
            key.code = KeyCode::BackTab;
        }
        key
    }

    fn parse(mut text: &str) -> Option<Self> {
        let mut modifiers = KeyModifiers::NONE;
        while let Some((modifier, rest)) = text.split_once('+') {
            modifiers |= match modifier {
                "Ctrl" => KeyModifiers::CONTROL,
                "Alt" => KeyModifiers::ALT,
                "Shift" => KeyModifiers::SHIFT,
                "Super" => KeyModifiers::SUPER,
                _ => return None,
            };
            text = rest;
        }
        use KeyCode::*;
        let code = match text {
            "Backspace" => Backspace,
            "Delete" => Delete,
            "Enter" => Enter,
            "Esc" => Esc,
            "Left" => Left,
            "Right" => Right,
            "Up" => Up,
            "Down" => Down,
            "Home" => Home,
            "End" => End,
            "Page Up" => PageUp,
            "Page Down" => PageDown,
            "Tab" => Tab,
            "Insert" => Insert,
            "Space" => Char(' '),
            "Plus" => Char('+'),
            key if key.starts_with('F') && key.len() > 1 => F(key[1..].parse().ok()?),
            key => {
                let mut characters = key.chars();
                let character = characters.next()?.to_ascii_lowercase();
                if characters.next().is_some() {
                    return None;
                }
                Char(character)
            }
        };
        Some(Self(code, modifiers))
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (modifier, name) in [
            (KeyModifiers::CONTROL, "Ctrl"),
            (KeyModifiers::ALT, "Alt"),
            (KeyModifiers::SHIFT, "Shift"),
            (KeyModifiers::SUPER, "Super"),
        ] {
            if self.1.contains(modifier) {
                write!(output, "{name}+")?;
            }
        }
        match self.0 {
            KeyCode::Char('+') => output.write_str("Plus"),
            KeyCode::Char(' ') => output.write_str("Space"),
            KeyCode::Char(character) => write!(output, "{}", character.to_ascii_uppercase()),
            KeyCode::Backspace => output.write_str("Backspace"),
            KeyCode::Delete => output.write_str("Delete"),
            KeyCode::Enter => output.write_str("Enter"),
            code => write!(output, "{code}"),
        }
    }
}

/// The part of the workbench that owns an incoming key.
#[derive(Clone, Copy)]
pub(crate) enum KeyContext {
    Editor,
    Preview,
    Explorer,
    Search,
    Terminal,
    Git,
    GitInput,
    Menu,
    Settings,
    Path,
    DialogInput,
    Choices,
    Discard,
    GithubSetup,
    Find,
}

impl KeyContext {
    const fn flag(self) -> u16 {
        1 << self as u16
    }
}

const EDITOR: u16 = KeyContext::Editor.flag();
const PREVIEW: u16 = KeyContext::Preview.flag();
const EXPLORER: u16 = KeyContext::Explorer.flag();
const SEARCH: u16 = KeyContext::Search.flag();
const TERMINAL: u16 = KeyContext::Terminal.flag();
const GIT: u16 = KeyContext::Git.flag();
const GIT_INPUT: u16 = KeyContext::GitInput.flag();
const MENU: u16 = KeyContext::Menu.flag();
const SETTINGS: u16 = KeyContext::Settings.flag();
const PATH: u16 = KeyContext::Path.flag();
const DIALOG_INPUT: u16 = KeyContext::DialogInput.flag();
const CHOICES: u16 = KeyContext::Choices.flag();
const DISCARD: u16 = KeyContext::Discard.flag();
const GITHUB_SETUP: u16 = KeyContext::GithubSetup.flag();
const FIND: u16 = KeyContext::Find.flag();
const WORKBENCH: u16 = EDITOR | PREVIEW | EXPLORER | SEARCH | GIT | GIT_INPUT;
const FIELDS: u16 = SEARCH | GIT_INPUT | PATH | DIALOG_INPUT | FIND;
const TEXT: u16 = EDITOR | FIELDS;
const DIALOG: u16 = MENU | SETTINGS | PATH | DIALOG_INPUT | CHOICES | DISCARD | GITHUB_SETUP | FIND;

const NONE: KeyModifiers = KeyModifiers::NONE;
const CTRL: KeyModifiers = KeyModifiers::CONTROL;
const ALT: KeyModifiers = KeyModifiers::ALT;
const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
const CTRL_SHIFT: KeyModifiers = CTRL.union(SHIFT);

pub(crate) struct Binding {
    id: &'static str,
    pub(crate) label: &'static str,
    pub(crate) default: Chord,
    pub(crate) variant: bool,
    contexts: u16,
}

pub(crate) enum ShortcutRow {
    Heading(&'static str),
    Binding(Binding),
}

macro_rules! binding {
    ($label:literal, $contexts:expr, $modifiers:ident, $code:expr) => {
        ShortcutRow::Binding(Binding {
            id: $label,
            label: $label,
            default: Chord($code, $modifiers),
            variant: false,
            contexts: $contexts,
        })
    };
    ($label:literal, $variant:literal, $contexts:expr, $modifiers:ident, $code:expr) => {
        ShortcutRow::Binding(Binding {
            id: concat!($label, ".", $variant),
            label: $label,
            default: Chord($code, $modifiers),
            variant: true,
            contexts: $contexts,
        })
    };
}

use KeyCode::*;
use ShortcutRow::Heading;

/// Display order and the actions available for keyboard customization.
pub(crate) const SHORTCUT_ROWS: &[ShortcutRow] = &[
    Heading("shortcuts-section-interface"),
    binding!("shortcut-menu", WORKBENCH | TERMINAL | MENU, NONE, F(10)),
    binding!("shortcut-menu-switch", "previous", MENU, NONE, Left),
    binding!("shortcut-menu-switch", "next", MENU, NONE, Right),
    binding!("shortcut-menu-select", "previous", MENU | CHOICES, NONE, Up),
    binding!("shortcut-menu-select", "next", MENU | CHOICES, NONE, Down),
    binding!(
        "shortcut-confirm",
        MENU | SETTINGS | PATH | DIALOG_INPUT | CHOICES,
        NONE,
        Enter
    ),
    binding!(
        "shortcut-cancel",
        DIALOG | EDITOR | PREVIEW | SEARCH | GIT_INPUT,
        NONE,
        Esc
    ),
    binding!("shortcut-discard", DISCARD, NONE, Char('y')),
    binding!("shortcut-refresh", WORKBENCH, NONE, F(5)),
    binding!("shortcut-focus", WORKBENCH | TERMINAL, NONE, F(6)),
    binding!("terminal-toggle", WORKBENCH | TERMINAL, CTRL, Char('`')),
    binding!("terminal-paste", TERMINAL, CTRL_SHIFT, Char('v')),
    binding!("shortcut-settings-field", "previous", SETTINGS, NONE, Up),
    binding!("shortcut-settings-field", "next", SETTINGS, NONE, Down),
    binding!("shortcut-settings-field", "tab", SETTINGS, NONE, Tab),
    binding!("shortcut-settings-field", "back-tab", SETTINGS, SHIFT, Tab),
    binding!("shortcut-settings-choice", "previous", SETTINGS, NONE, Left),
    binding!("shortcut-settings-choice", "next", SETTINGS, NONE, Right),
    binding!("shortcut-settings-toggle", SETTINGS, NONE, Char(' ')),
    Heading("shortcuts-section-files"),
    binding!("command-open-folder", WORKBENCH, CTRL_SHIFT, Char('o')),
    binding!("command-open-file", WORKBENCH, CTRL, Char('o')),
    binding!("button-browse", PATH, CTRL, Char('b')),
    binding!("command-save", WORKBENCH, CTRL, Char('s')),
    binding!("command-save-all", WORKBENCH, CTRL_SHIFT, Char('s')),
    binding!("command-markdown-preview", WORKBENCH, NONE, F(9)),
    binding!("command-markdown-preview-side", WORKBENCH, SHIFT, F(9)),
    binding!("command-close-tab", WORKBENCH, CTRL, Char('w')),
    binding!("command-close-all-tabs", WORKBENCH, CTRL_SHIFT, F(4)),
    binding!("command-quit", WORKBENCH | TERMINAL, CTRL, Char('q')),
    binding!("shortcut-tab-prev", WORKBENCH, NONE, F(7)),
    binding!("shortcut-tab-next", WORKBENCH, NONE, F(8)),
    Heading("shortcuts-section-explorer"),
    binding!("command-search-paths", WORKBENCH, CTRL, Char('p')),
    binding!("command-search-text", WORKBENCH, CTRL_SHIFT, Char('f')),
    binding!("shortcut-search-mode", SEARCH, NONE, Tab),
    binding!("shortcut-search-case", SEARCH | FIND, ALT, Char('c')),
    binding!("shortcut-search-whole-word", SEARCH | FIND, ALT, Char('w')),
    binding!("shortcut-search-regex", SEARCH, ALT, Char('r')),
    binding!(
        "shortcut-explorer-select",
        "previous",
        EXPLORER | SEARCH,
        NONE,
        Up
    ),
    binding!(
        "shortcut-explorer-select",
        "next",
        EXPLORER | SEARCH,
        NONE,
        Down
    ),
    binding!(
        "shortcut-explorer-select",
        "page-up",
        EXPLORER | SEARCH,
        NONE,
        PageUp
    ),
    binding!(
        "shortcut-explorer-select",
        "page-down",
        EXPLORER | SEARCH,
        NONE,
        PageDown
    ),
    binding!("shortcut-explorer-select", "first", EXPLORER, NONE, Home),
    binding!("shortcut-explorer-select", "last", EXPLORER, NONE, End),
    binding!("shortcut-explorer-toggle", "collapse", EXPLORER, NONE, Left),
    binding!("shortcut-explorer-toggle", "expand", EXPLORER, NONE, Right),
    binding!("shortcut-explorer-open", EXPLORER | SEARCH, NONE, Enter),
    Heading("shortcuts-section-git"),
    binding!("shortcut-git-scroll", "up", GIT, NONE, Up),
    binding!("shortcut-git-scroll", "down", GIT, NONE, Down),
    binding!("shortcut-git-scroll", "page-up", GIT, NONE, PageUp),
    binding!("shortcut-git-scroll", "page-down", GIT, NONE, PageDown),
    binding!("shortcut-git-edit", GIT, NONE, Enter),
    binding!("shortcut-git-commit", GIT_INPUT, NONE, Enter),
    binding!(
        "shortcut-github-copy-install",
        "number",
        GITHUB_SETUP,
        NONE,
        Char('1')
    ),
    binding!(
        "shortcut-github-copy-install",
        "enter",
        GITHUB_SETUP,
        NONE,
        Enter
    ),
    binding!("github-cli-copy-sign-in", GITHUB_SETUP, NONE, Char('2')),
    Heading("shortcuts-section-editor"),
    binding!(
        "command-find-in-document",
        WORKBENCH | FIND,
        CTRL,
        Char('f')
    ),
    binding!("shortcut-find-next", FIND, NONE, Enter),
    binding!("shortcut-find-previous", FIND, SHIFT, Enter),
    binding!("shortcut-arrows", "left", TEXT | PREVIEW, NONE, Left),
    binding!("shortcut-arrows", "right", TEXT | PREVIEW, NONE, Right),
    binding!("shortcut-arrows", "up", EDITOR | PREVIEW, NONE, Up),
    binding!("shortcut-arrows", "down", EDITOR | PREVIEW, NONE, Down),
    binding!("shortcut-line-edges", "start", TEXT | PREVIEW, NONE, Home),
    binding!("shortcut-line-edges", "end", TEXT | PREVIEW, NONE, End),
    binding!("shortcut-file-edges", "start", TEXT | PREVIEW, CTRL, Home),
    binding!("shortcut-file-edges", "end", TEXT | PREVIEW, CTRL, End),
    binding!(
        "shortcut-page",
        "up",
        EDITOR | PREVIEW | CHOICES,
        NONE,
        PageUp
    ),
    binding!(
        "shortcut-page",
        "down",
        EDITOR | PREVIEW | CHOICES,
        NONE,
        PageDown
    ),
    binding!("shortcut-word", "left", TEXT, CTRL, Left),
    binding!("shortcut-word", "right", TEXT, CTRL, Right),
    binding!("shortcut-paragraph", "up", EDITOR, CTRL, Up),
    binding!("shortcut-paragraph", "down", EDITOR, CTRL, Down),
    binding!("shortcut-select-all", TEXT, CTRL, Char('a')),
    binding!("shortcut-select-extend", "left", TEXT, SHIFT, Left),
    binding!("shortcut-select-extend", "right", TEXT, SHIFT, Right),
    binding!("shortcut-select-extend", "up", EDITOR, SHIFT, Up),
    binding!("shortcut-select-extend", "down", EDITOR, SHIFT, Down),
    binding!("shortcut-select-extend", "line-start", TEXT, SHIFT, Home),
    binding!("shortcut-select-extend", "line-end", TEXT, SHIFT, End),
    binding!(
        "shortcut-select-extend",
        "file-start",
        TEXT,
        CTRL_SHIFT,
        Home
    ),
    binding!("shortcut-select-extend", "file-end", TEXT, CTRL_SHIFT, End),
    binding!("shortcut-select-extend", "page-up", EDITOR, SHIFT, PageUp),
    binding!(
        "shortcut-select-extend",
        "page-down",
        EDITOR,
        SHIFT,
        PageDown
    ),
    binding!("shortcut-select-word", "left", TEXT, CTRL_SHIFT, Left),
    binding!("shortcut-select-word", "right", TEXT, CTRL_SHIFT, Right),
    binding!("shortcut-select-line", "up", EDITOR, CTRL_SHIFT, Up),
    binding!("shortcut-select-line", "down", EDITOR, CTRL_SHIFT, Down),
    binding!("shortcut-copy", TEXT | EXPLORER, CTRL, Char('c')),
    binding!("shortcut-cut", TEXT, CTRL, Char('x')),
    binding!("shortcut-paste", TEXT, CTRL, Char('v')),
    binding!("shortcut-undo", TEXT, CTRL, Char('z')),
    binding!("shortcut-redo", "primary", TEXT, CTRL, Char('y')),
    binding!("shortcut-redo", "alternate", TEXT, CTRL_SHIFT, Char('z')),
    binding!("shortcut-delete", "backward", TEXT, NONE, Backspace),
    binding!("shortcut-delete", "forward", TEXT, NONE, Delete),
    binding!("shortcut-delete-word", "backward", TEXT, CTRL, Backspace),
    binding!("shortcut-delete-word", "forward", TEXT, CTRL, Delete),
    binding!("shortcut-overwrite-mode", EDITOR, NONE, Insert),
    binding!("shortcut-completion", "primary", EDITOR, CTRL, Char(' ')),
    binding!("shortcut-completion", "alternate", EDITOR, NONE, F(4)),
    binding!("shortcut-indent", EDITOR, NONE, Tab),
    binding!("shortcut-newline", EDITOR, NONE, Enter),
];

pub(crate) fn binding(row: usize) -> Option<&'static Binding> {
    match SHORTCUT_ROWS.get(row)? {
        ShortcutRow::Binding(binding) => Some(binding),
        ShortcutRow::Heading(_) => None,
    }
}

fn bindings() -> impl Iterator<Item = &'static Binding> {
    (0..SHORTCUT_ROWS.len()).filter_map(binding)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ShortcutError {
    Conflict { row: usize },
    Reserved,
    Storage,
}

#[derive(Default, PartialEq, Eq)]
pub(crate) struct Shortcuts(BTreeMap<&'static str, Chord>);

impl Shortcuts {
    pub(crate) fn key(&self, binding: &Binding) -> Chord {
        self.0.get(binding.id).copied().unwrap_or(binding.default)
    }

    pub(crate) fn display(&self, label: &str) -> String {
        bindings()
            .find(|item| item.label == label)
            .map(|item| self.key(item).to_string())
            .unwrap_or_default()
    }

    pub(crate) fn discard_key(&self, language: Language) -> String {
        self.0.get("shortcut-discard").map_or_else(
            || language.yes_key().to_ascii_uppercase().to_string(),
            ToString::to_string,
        )
    }

    /// Translates the active chord, suppressing an old binding after it moves.
    ///
    /// Unregistered keys pass through for typing, fixed modal controls, and shells.
    pub(crate) fn translate(&self, key: KeyEvent, context: KeyContext) -> Option<KeyEvent> {
        if self.0.is_empty() {
            return Some(key);
        }
        let chord = Chord::from_event(key);
        let active = || bindings().filter(|item| item.contexts & context.flag() != 0);
        if let Some(item) = active().find(|item| self.key(item) == chord) {
            return Some(if chord == item.default {
                key
            } else {
                item.default.translate(key)
            });
        }
        (!active().any(|item| item.default == chord)).then_some(key)
    }

    fn assign(&mut self, item: &Binding, chord: Chord) -> Result<(), ShortcutError> {
        if let Some(row) = (0..SHORTCUT_ROWS.len()).find(|&row| {
            binding(row).is_some_and(|other| {
                other.id != item.id
                    && other.contexts & item.contexts != 0
                    && self.key(other) == chord
            })
        }) {
            return Err(ShortcutError::Conflict { row });
        }
        if chord == item.default {
            self.0.remove(item.id);
        } else {
            if !valid_override(item, chord) {
                return Err(ShortcutError::Reserved);
            }
            self.0.insert(item.id, chord);
        }
        Ok(())
    }

    /// Loads saved overrides, ignoring unknown, invalid or conflicting entries.
    pub(super) fn load(folder: &Path) -> io::Result<Self> {
        let file = match File::open(folder.join(FILE_NAME)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let stored = serde_json::from_reader::<_, BTreeMap<String, String>>(file.take(64 * 1024))
            .unwrap_or_default();
        let mut shortcuts = Self(
            bindings()
                .filter_map(|item| {
                    let chord = Chord::parse(stored.get(item.id)?)?;
                    (chord != item.default && valid_override(item, chord))
                        .then_some((item.id, chord))
                })
                .collect(),
        );
        // Validate the complete set so a user can swap two defaults. If the
        // file was edited externally, keep defaults ahead of colliding overrides.
        while let Some(id) = shortcuts.conflicting_override() {
            shortcuts.0.remove(id);
        }
        Ok(shortcuts)
    }

    fn conflicting_override(&self) -> Option<&'static str> {
        for item in bindings().filter(|item| self.0.contains_key(item.id)) {
            if let Some(other) = bindings().find(|other| {
                other.id != item.id
                    && other.contexts & item.contexts != 0
                    && self.key(other) == self.key(item)
            }) {
                return Some(if self.0.contains_key(other.id) {
                    other.id
                } else {
                    item.id
                });
            }
        }
        None
    }

    /// Updates one binding against the latest on-disk version under an instance lock.
    pub(super) fn save(
        folder: &Path,
        row: usize,
        chord: Option<Chord>,
    ) -> Result<Self, ShortcutError> {
        let item = binding(row).ok_or(ShortcutError::Reserved)?;
        std::fs::create_dir_all(folder).map_err(|_| ShortcutError::Storage)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(folder.join("shortcuts.lock"))
            .map_err(|_| ShortcutError::Storage)?;
        lock.lock().map_err(|_| ShortcutError::Storage)?;
        let mut shortcuts = Self::load(folder).map_err(|_| ShortcutError::Storage)?;
        shortcuts.assign(item, chord.unwrap_or(item.default))?;
        let values: BTreeMap<_, _> = shortcuts
            .0
            .iter()
            .map(|(id, key)| (*id, key.to_string()))
            .collect();
        let contents = serde_json::to_vec_pretty(&values).map_err(|_| ShortcutError::Storage)?;
        write_atomically(folder, FILE_NAME, &contents).map_err(|_| ShortcutError::Storage)?;
        Ok(shortcuts)
    }
}

fn valid_override(item: &Binding, chord: Chord) -> bool {
    let Chord(code, modifiers) = chord;
    if !(modifiers - (CTRL | SHIFT | ALT | KeyModifiers::SUPER)).is_empty() {
        return false;
    }
    match code {
        Char(character) => {
            !character.is_control()
                && modifiers.intersects(CTRL | ALT | KeyModifiers::SUPER)
                && !modifiers.contains(CTRL | ALT)
        }
        F(1..=24) => true,
        Esc => false, // Always available to leave shortcut capture.
        Left | Right | Up | Down | Home | End | PageUp | PageDown | Enter | Backspace | Delete
        | Tab | Insert => {
            bindings().any(|other| chord == other.default && item.contexts & other.contexts != 0)
                || modifiers.intersects(CTRL | ALT | KeyModifiers::SUPER)
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/settings/shortcuts.rs"]
mod tests;
