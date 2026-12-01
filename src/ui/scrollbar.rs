//! Draws a vertical scrollbar and exposes the exact cells used for mouse input.

use ratatui::{Frame, layout::Rect, style::Style, symbols::scrollbar::DOUBLE_VERTICAL};

/// The rendered scrollbar and its scroll range in document rows.
#[derive(Clone, Copy, Default)]
pub(crate) struct ScrollTarget {
    pub(crate) track: Rect,
    pub(crate) thumb: Rect,
    last: usize,
}

impl ScrollTarget {
    /// Maps a pointer row back to a viewport origin, preserving where it grabbed the thumb.
    pub(crate) fn top_at(self, row: u16, grab_offset: u16) -> usize {
        let travel = self.track.height - self.thumb.height;
        let start = row.saturating_sub(self.track.y + grab_offset).min(travel);
        scale(usize::from(start), self.last, usize::from(travel))
    }
}

/// Draws a scrollbar for a nonempty, scrollable viewport at least two rows tall.
pub(super) fn draw(
    frame: &mut Frame<'_>,
    track: Rect,
    top: usize,
    last: usize,
    thumb_style: Style,
    track_style: Style,
) -> ScrollTarget {
    let height = usize::from(track.height);
    // Leave at least one cell of travel even when only one row is hidden.
    let thumb_height = scale(height, height, height + last).clamp(1, height - 1);
    let thumb_y = track.y + scale(top.min(last), height - thumb_height, last) as u16;
    let thumb = Rect::new(track.x, thumb_y, 1, thumb_height as u16);
    for y in track.top()..track.bottom() {
        let cell = &mut frame.buffer_mut()[(track.x, y)];
        if (thumb.top()..thumb.bottom()).contains(&y) {
            cell.set_symbol(DOUBLE_VERTICAL.thumb)
                .set_style(thumb_style);
        } else {
            cell.set_symbol(DOUBLE_VERTICAL.track)
                .set_style(track_style);
        }
    }
    ScrollTarget { track, thumb, last }
}

/// Scales a row offset with nearest-cell rounding.
fn scale(value: usize, range: usize, extent: usize) -> usize {
    if extent == 0 {
        return 0;
    }
    let extent = extent as u64;
    ((value as u64 * range as u64 + extent / 2) / extent) as usize
}
