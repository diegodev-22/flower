//! Defines the border color presets and their stable preference identifiers.
//!
//! The settings dialog displays a localized label, but persistence uses the
//! separate identifier so a locale change does not affect saved choices.

/// A color preset shared by the explorer and editor borders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BorderColor {
    #[default]
    Gray,
    Pink,
    Green,
    Red,
    Blue,
    Purple,
    Orange,
    Yellow,
    Cyan,
}

impl BorderColor {
    pub(crate) const ALL: [Self; 9] = [
        Self::Gray,
        Self::Pink,
        Self::Green,
        Self::Red,
        Self::Blue,
        Self::Purple,
        Self::Orange,
        Self::Yellow,
        Self::Cyan,
    ];

    /// Returns the persisted identifier and its localized label key.
    pub(crate) fn details(self) -> (&'static str, &'static str) {
        match self {
            Self::Gray => ("gray", "color-gray"),
            Self::Pink => ("pink", "color-pink"),
            Self::Green => ("green", "color-green"),
            Self::Red => ("red", "color-red"),
            Self::Blue => ("blue", "color-blue"),
            Self::Purple => ("purple", "color-purple"),
            Self::Orange => ("orange", "color-orange"),
            Self::Yellow => ("yellow", "color-yellow"),
            Self::Cyan => ("cyan", "color-cyan"),
        }
    }
}
