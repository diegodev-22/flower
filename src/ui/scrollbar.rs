//! Draws scrollbars and exposes the exact cells used for mouse input.
//!
//! Drawing maps a viewport origin to thumb travel along a track. Dragging
//! uses the inverse mapping with the same axis and rounded cell coordinates.

use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::Style,
    symbols::scrollbar::DOUBLE_VERTICAL,
};

/// Selects the terminal coordinate and extent along a scrollbar.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Axis {
    #[default]
    Vertical,
    Horizontal,
}

impl Axis {
    pub(crate) fn position(self, point: Position) -> u16 {
        match self {
            Self::Vertical => point.y,
            Self::Horizontal => point.x,
        }
    }

    pub(crate) fn extent(self, area: Rect) -> u16 {
        match self {
            Self::Vertical => area.height,
            Self::Horizontal => area.width,
        }
    }

    fn segment(self, track: Rect, offset: u16, length: u16) -> Rect {
        match self {
            Self::Vertical => Rect::new(track.x, track.y + offset, 1, length),
            Self::Horizontal => Rect::new(track.x + offset, track.y, length, 1),
        }
    }
}

/// The rendered scrollbar and its scroll range along the selected axis.
#[derive(Clone, Copy, Default)]
pub(crate) struct ScrollTarget {
    pub(crate) track: Rect,
    pub(crate) thumb: Rect,
    last: usize,
    pub(crate) axis: Axis,
}

impl ScrollTarget {
    /// Maps a pointer back to a viewport origin, preserving where it grabbed the thumb.
    ///
    /// `grab_offset` is measured in cells along the track. Pointer positions
    /// beyond either end clamp to the corresponding scroll limit.
    pub(crate) fn origin_at(self, point: Position, grab_offset: u16) -> usize {
        let travel = self.axis.extent(self.track) - self.axis.extent(self.thumb);
        let track_start = self.axis.position(self.track.as_position());
        let start = self
            .axis
            .position(point)
            .saturating_sub(track_start + grab_offset)
            .min(travel);
        scale(usize::from(start), self.last, usize::from(travel))
    }
}

/// Draws a scrollbar whose track spans at least two cells on its axis.
///
/// `origin` is the current viewport offset and `last` is its maximum, in
/// the view's scroll units. The returned target retains the track geometry
/// for pointer input.
pub(super) fn draw(
    frame: &mut Frame<'_>,
    track: Rect,
    axis: Axis,
    origin: usize,
    last: usize,
    thumb_style: Style,
    track_style: Style,
) -> ScrollTarget {
    let extent = usize::from(axis.extent(track));
    // Leave at least one cell of travel even when only one row or column is hidden.
    let size = scale(extent, extent, extent + last).clamp(1, extent - 1);
    let offset = scale(origin.min(last), extent - size, last) as u16;
    let thumb = axis.segment(track, offset, size as u16);
    let (thumb_symbol, track_symbol) = match axis {
        Axis::Vertical => (DOUBLE_VERTICAL.thumb, DOUBLE_VERTICAL.track),
        // A centered stroke looks thin without reducing the mouse target.
        Axis::Horizontal => ("━", "─"),
    };
    for offset in 0..extent as u16 {
        let point = axis.segment(track, offset, 1).as_position();
        let cell = &mut frame.buffer_mut()[(point.x, point.y)];
        if thumb.contains(point) {
            cell.set_symbol(thumb_symbol).set_style(thumb_style);
        } else {
            cell.set_symbol(track_symbol).set_style(track_style);
        }
    }
    ScrollTarget {
        track,
        thumb,
        last,
        axis,
    }
}

/// Maps an offset from `extent` into `range`, rounding to the nearest integer.
fn scale(value: usize, range: usize, extent: usize) -> usize {
    if extent == 0 {
        return 0;
    }
    let extent = extent as u64;
    ((value as u64 * range as u64 + extent / 2) / extent) as usize
}
