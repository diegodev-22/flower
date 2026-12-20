//! Theme colors for all workbench surfaces and semantic accents.
//!
//! Dark and Light use explicit canvas colors, while Terminal inherits the
//! host's default foreground, background, and ANSI palette. Syntax roles are
//! resolved here when text is drawn.

use std::ops::{Deref, DerefMut};

use ratatui::{
    Frame,
    layout::Position,
    style::{Color, Modifier, Style},
};

use crate::{
    editor::syntax::SyntaxColor,
    settings::{BorderColor, Theme},
};

/// A terminal frame paired with the palette used to paint it.
pub(super) struct UiFrame<'a, 'terminal> {
    frame: &'a mut Frame<'terminal>,
    pub(super) palette: &'static Palette,
}

impl<'a, 'terminal> UiFrame<'a, 'terminal> {
    pub(super) fn new(frame: &'a mut Frame<'terminal>, theme: Theme) -> Self {
        Self {
            frame,
            palette: theme.palette(),
        }
    }

    /// Sets the native caret position when it falls inside the frame.
    pub(super) fn set_cursor_position(&mut self, position: impl Into<Position>) {
        let position = position.into();
        if self.frame.area().contains(position) {
            self.frame.set_cursor_position(position);
        }
    }
}

impl<'terminal> Deref for UiFrame<'_, 'terminal> {
    type Target = Frame<'terminal>;

    fn deref(&self) -> &Self::Target {
        self.frame
    }
}

impl DerefMut for UiFrame<'_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.frame
    }
}

pub(super) struct Palette {
    pub(super) theme: Theme,
    pub(super) background: Color,
    pub(super) pane: Color,
    pub(super) bar: Color,
    pub(super) text: Color,
    pub(super) muted: Color,
    pub(super) accent: Color,
    pub(super) ink: Color,
    pub(super) warning: Color,
    pub(super) added: Color,
    pub(super) removed: Color,
    pub(super) modified: Color,
    pub(super) scroll_thumb: Color,
    pub(super) scroll_track: Color,
    pub(super) selection: Color,
    pub(super) selection_text: Color,
    pub(super) tree_guide: Color,
    pub(super) indent_guide: Color,
    pub(super) active_indent_guide: Color,
    pub(super) tab_close: Color,
    pub(super) git_author: Color,
    pub(super) diff_added: Style,
    pub(super) diff_removed: Style,
    borders: [Color; 9],
    syntax: [Color; 7],
    console_text: [Color; 16],
}

impl Theme {
    pub(super) fn palette(self) -> &'static Palette {
        match self {
            Self::Dark => &DARK,
            Self::Light => &LIGHT,
            Self::Terminal => &TERMINAL,
        }
    }
}

impl Palette {
    pub(super) fn canvas(&self) -> Style {
        Style::new().fg(self.text).bg(self.background)
    }

    /// Styles selected text with a high-contrast surface or terminal reverse video.
    ///
    /// Fixed themes use a dedicated foreground/background pair so syntax
    /// colors cannot make a selection hard to read. Terminal mode reverses
    /// the host defaults without painting a fixed background.
    pub(super) fn selected_text(&self) -> Style {
        if self.theme == Theme::Terminal {
            Style::new()
                .fg(Color::Reset)
                .bg(Color::Reset)
                .add_modifier(Modifier::REVERSED)
        } else {
            Style::new().fg(self.selection_text).bg(self.selection)
        }
    }

    /// Marks a selected row without painting over the terminal's background.
    pub(super) fn selected_surface(&self, surface: Style, selected: bool) -> Style {
        if !selected {
            surface
        } else if self.theme == Theme::Terminal {
            surface.add_modifier(Modifier::REVERSED)
        } else {
            surface.bg(self.selection)
        }
    }

    pub(super) fn border(&self, color: BorderColor) -> Color {
        self.borders[color as usize]
    }

    /// Styles an action button with the selected workbench border color.
    ///
    /// Fixed themes use their paired foreground. Terminal mode uses black for
    /// the bright presets and white for blue, which has stronger contrast.
    pub(super) fn border_button(&self, background: Color) -> Style {
        let foreground = match (self.theme, background) {
            (Theme::Terminal, Color::Indexed(12)) => Color::White,
            (Theme::Terminal, _) => Color::Black,
            _ => self.ink,
        };
        Style::new().fg(foreground).bg(background)
    }

    /// Keeps toolbar controls legible on both fixed and inherited backgrounds.
    pub(super) fn toolbar_button(&self, hovered: bool) -> Style {
        if hovered {
            self.selected_text().add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(self.text).bg(self.bar)
        }
    }

    pub(super) fn workbench_border(&self, color: BorderColor, focused: bool) -> Style {
        let border = Style::new().fg(self.border(color));
        if focused {
            border
        } else {
            border.add_modifier(Modifier::DIM)
        }
    }

    pub(super) fn syntax(&self, color: SyntaxColor) -> Color {
        self.syntax[color as usize]
    }

    /// Resolves shell text against the workbench canvas while honoring explicit color pairs.
    pub(super) fn console(&self, foreground: vt100::Color, background: vt100::Color) -> Style {
        use vt100::Color::Default;

        let background_color = terminal_color(background, self.background);
        let foreground_color = match (foreground, background) {
            (vt100::Color::Idx(index @ 0..=15), Default) => self.console_text[usize::from(index)],
            (Default, Default) => self.text,
            (Default, component) => terminal_ink(component),
            (component, _) => terminal_color(component, self.text),
        };
        Style::new().fg(foreground_color).bg(background_color)
    }

    /// Keeps Git graph lanes distinct using the theme's available colors.
    pub(super) fn branch(&self, index: usize) -> Color {
        match self.theme {
            Theme::Terminal => {
                const ANSI_BRANCHES: [Color; 6] = [
                    Color::Indexed(3),
                    Color::Indexed(4),
                    Color::Indexed(5),
                    Color::Indexed(6),
                    Color::Indexed(2),
                    Color::Indexed(1),
                ];
                ANSI_BRANCHES[index % ANSI_BRANCHES.len()]
            }
            Theme::Dark | Theme::Light => {
                if index == 0 {
                    return if self.theme == Theme::Dark {
                        rgb(0xda995f)
                    } else {
                        rgb(0x91440e)
                    };
                }
                let (low, high) = if self.theme == Theme::Dark {
                    (48, 255)
                } else {
                    (20, 124)
                };
                let hue = (index * 137 % 360) as u16;
                let rising = ((high - low) * (hue % 60) / 60) as u8;
                let (low, high) = (low as u8, high as u8);
                let falling = high - rising;
                match hue / 60 {
                    0 => Color::Rgb(high, low + rising, low),
                    1 => Color::Rgb(falling, high, low),
                    2 => Color::Rgb(low, high, low + rising),
                    3 => Color::Rgb(low, falling, high),
                    4 => Color::Rgb(low + rising, low, high),
                    _ => Color::Rgb(high, low, falling),
                }
            }
        }
    }
}

const fn rgb(value: u32) -> Color {
    Color::Rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn terminal_color(color: vt100::Color, default: Color) -> Color {
    match color {
        vt100::Color::Default => default,
        vt100::Color::Idx(index) => Color::Indexed(index),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Supplies readable default text if a shell program sets only the background.
fn terminal_ink(background: vt100::Color) -> Color {
    let (red, green, blue) = match background {
        vt100::Color::Idx(index @ 0..=15) => {
            // Approximate the standard ANSI swatches; the host owns indexed
            // colors for programs that specify a background explicitly.
            let (r, g, b) = if index == 8 {
                (128, 128, 128)
            } else {
                let level = if index < 8 { 170 } else { 255 };
                (
                    if index & 1 != 0 { level } else { 0 },
                    if index & 2 != 0 { level } else { 0 },
                    if index & 4 != 0 { level } else { 0 },
                )
            };
            (r, g, b)
        }
        vt100::Color::Idx(index @ 16..=231) => {
            let value = u16::from(index - 16);
            let level = |component| {
                if component == 0 {
                    0
                } else {
                    55 + 40 * component
                }
            };
            (level(value / 36), level(value / 6 % 6), level(value % 6))
        }
        vt100::Color::Idx(index) => {
            let gray = 8 + 10 * u16::from(index - 232);
            (gray, gray, gray)
        }
        vt100::Color::Rgb(r, g, b) => (u16::from(r), u16::from(g), u16::from(b)),
        vt100::Color::Default => return Color::White,
    };
    let brightness = 299 * u32::from(red) + 587 * u32::from(green) + 114 * u32::from(blue);
    if brightness >= 130_000 {
        Color::Rgb(0, 0, 0)
    } else {
        Color::Rgb(255, 255, 255)
    }
}

const DARK: Palette = Palette {
    theme: Theme::Dark,
    background: rgb(0x121212),
    pane: rgb(0x0e0e0e),
    bar: rgb(0x1c1c1c),
    text: rgb(0xe8e8e8),
    muted: rgb(0xaaaaaa),
    accent: rgb(0xdadada),
    ink: rgb(0x000000),
    warning: rgb(0xf5c065),
    added: rgb(0x73c991),
    removed: rgb(0xf18282),
    modified: rgb(0xf6d671),
    scroll_thumb: rgb(0x828282),
    scroll_track: rgb(0x4a4a4a),
    selection: rgb(0x767676),
    selection_text: Color::White,
    tree_guide: rgb(0x4f555f),
    indent_guide: rgb(0x444952),
    active_indent_guide: rgb(0x656d7a),
    tab_close: rgb(0x4c4c4c),
    git_author: rgb(0x91969f),
    diff_added: Style::new().fg(rgb(0x91dea3)).bg(rgb(0x173421)),
    diff_removed: Style::new().fg(rgb(0xffa3a6)).bg(rgb(0x3c1b1d)),
    borders: [
        rgb(0xdadada),
        rgb(0xf49bcc),
        rgb(0x84db96),
        rgb(0xf47777),
        rgb(0x79b1fa),
        rgb(0xbe95f9),
        rgb(0xf7a362),
        rgb(0xf6d671),
        rgb(0x69d7de),
    ],
    syntax: [
        rgb(0xe8e8e8),
        rgb(0xd1aafa),
        rgb(0xa7dfa1),
        rgb(0xf8c989),
        rgb(0x8bd9e8),
        rgb(0x9dcafd),
        rgb(0xc9c9c9),
    ],
    console_text: [
        rgb(0x9a9a9a),
        rgb(0xe47780),
        rgb(0x73c991),
        rgb(0xe4bd6c),
        rgb(0x81acf4),
        rgb(0xcf9ce8),
        rgb(0x78cdde),
        rgb(0xc4cbd5),
        rgb(0xacb5c2),
        rgb(0xff979d),
        rgb(0x9de3a6),
        rgb(0xffdb8e),
        rgb(0xa9c6ff),
        rgb(0xe6bae6),
        rgb(0xa0e7ee),
        rgb(0xf5f6f8),
    ],
};

const LIGHT: Palette = Palette {
    theme: Theme::Light,
    background: rgb(0xf5f7fa),
    pane: rgb(0xffffff),
    bar: rgb(0xe4eaf2),
    text: rgb(0x212936),
    muted: rgb(0x4d5c70),
    accent: rgb(0x244e7b),
    ink: rgb(0xffffff),
    warning: rgb(0x754705),
    added: rgb(0x196239),
    removed: rgb(0xa12539),
    modified: rgb(0x805400),
    scroll_thumb: rgb(0x63768d),
    scroll_track: rgb(0xa9b6c6),
    selection: rgb(0x767676),
    selection_text: Color::Black,
    tree_guide: rgb(0x75869b),
    indent_guide: rgb(0xa2aebe),
    active_indent_guide: rgb(0x6f8198),
    tab_close: rgb(0xc9d4e2),
    git_author: rgb(0x506177),
    diff_added: Style::new().fg(rgb(0x185432)).bg(rgb(0xdbeee2)),
    diff_removed: Style::new().fg(rgb(0x952538)).bg(rgb(0xf6e1e4)),
    borders: [
        rgb(0x57667a),
        rgb(0x9a3c77),
        rgb(0x286744),
        rgb(0xa52f3b),
        rgb(0x2e5c9b),
        rgb(0x6d469c),
        rgb(0x90450f),
        rgb(0x775600),
        rgb(0x226771),
    ],
    syntax: [
        rgb(0x212936),
        rgb(0x653586),
        rgb(0x225937),
        rgb(0x78430d),
        rgb(0x0c5564),
        rgb(0x2c5288),
        rgb(0x4f5d6b),
    ],
    console_text: [
        rgb(0x182030),
        rgb(0x931c2e),
        rgb(0x135c36),
        rgb(0x795004),
        rgb(0x2b5293),
        rgb(0x70397f),
        rgb(0x246371),
        rgb(0x536174),
        rgb(0x555764),
        rgb(0xaa2937),
        rgb(0x14653f),
        rgb(0x7d4f11),
        rgb(0x315da1),
        rgb(0x863d89),
        rgb(0x236775),
        rgb(0x3b4a5d),
    ],
};

const TERMINAL: Palette = Palette {
    theme: Theme::Terminal,
    background: Color::Reset,
    pane: Color::Reset,
    bar: Color::Reset,
    text: Color::Reset,
    muted: Color::Indexed(8),
    accent: Color::Indexed(4),
    ink: Color::Indexed(15),
    warning: Color::Indexed(3),
    added: Color::Indexed(2),
    removed: Color::Indexed(1),
    modified: Color::Indexed(3),
    scroll_thumb: Color::Indexed(7),
    scroll_track: Color::Indexed(8),
    selection: Color::Reset,
    selection_text: Color::Reset,
    tree_guide: Color::Indexed(8),
    indent_guide: Color::Indexed(8),
    active_indent_guide: Color::Indexed(7),
    tab_close: Color::Indexed(8),
    git_author: Color::Indexed(8),
    diff_added: Style::new().fg(Color::Indexed(10)).bg(Color::Reset),
    diff_removed: Style::new().fg(Color::Indexed(9)).bg(Color::Reset),
    borders: [
        Color::Indexed(7),
        // ANSI bright magenta often looks violet; preserve the pink preset with truecolor.
        rgb(0xf49bcc),
        Color::Indexed(10),
        Color::Indexed(9),
        Color::Indexed(12),
        Color::Indexed(13),
        Color::Indexed(11),
        Color::Indexed(3),
        Color::Indexed(14),
    ],
    syntax: [
        Color::Reset,
        Color::Indexed(13),
        Color::Indexed(10),
        Color::Indexed(11),
        Color::Indexed(14),
        Color::Indexed(12),
        Color::Indexed(8),
    ],
    console_text: [
        Color::Indexed(0),
        Color::Indexed(1),
        Color::Indexed(2),
        Color::Indexed(3),
        Color::Indexed(4),
        Color::Indexed(5),
        Color::Indexed(6),
        Color::Indexed(7),
        Color::Indexed(8),
        Color::Indexed(9),
        Color::Indexed(10),
        Color::Indexed(11),
        Color::Indexed(12),
        Color::Indexed(13),
        Color::Indexed(14),
        Color::Indexed(15),
    ],
};

#[cfg(test)]
#[path = "../../tests/unit/ui/palette.rs"]
mod tests;
