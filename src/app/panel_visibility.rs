//! Tracks workbench panel transitions and the menu bar's idle deadline.
//!
//! Input sets visibility targets; the terminal loop advances the transitions.
//! Rendering only reads the resulting positions, so it can run without timers.

use std::time::{Duration, Instant};

use super::{App, Overlay};

const MENU_IDLE: Duration = Duration::from_secs(5);
const SLIDE_TIME: Duration = Duration::from_millis(128);
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const OPEN: u16 = 1024;

pub(super) struct PanelVisibility {
    explorer: Slide,
    menu: Slide,
    menu_hide_at: Option<Instant>,
}

impl PanelVisibility {
    pub(super) fn new(hide_explorer: bool, auto_hide_menu: bool, now: Instant) -> Self {
        Self {
            explorer: Slide::new(!hide_explorer),
            menu: Slide::new(true),
            menu_hide_at: auto_hide_menu.then_some(now + MENU_IDLE),
        }
    }
}

struct Slide {
    position: u16,
    target: u16,
    motion: Option<(Instant, u16)>,
}

impl Slide {
    fn new(visible: bool) -> Self {
        let position = if visible { OPEN } else { 0 };
        Self {
            position,
            target: position,
            motion: None,
        }
    }

    fn set_visible(&mut self, visible: bool, now: Instant) {
        let target = if visible { OPEN } else { 0 };
        if target != self.target {
            self.advance(now);
            self.target = target;
            self.motion = (self.position != target).then_some((now, self.position));
        }
    }

    fn advance(&mut self, now: Instant) -> bool {
        let Some((start, origin)) = self.motion else {
            return false;
        };
        let elapsed = now.saturating_duration_since(start);
        let previous = self.position;
        if elapsed >= SLIDE_TIME {
            self.position = self.target;
            self.motion = None;
        } else {
            let progress = elapsed.as_secs_f64() / SLIDE_TIME.as_secs_f64();
            // Smoothstep avoids a sudden jump when a slide starts or settles.
            let eased = progress * progress * (3.0 - 2.0 * progress);
            self.position = (f64::from(origin)
                + f64::from(i32::from(self.target) - i32::from(origin)) * eased)
                .round() as u16;
        }
        self.position != previous
    }

    fn cells(&self, size: u16) -> u16 {
        (u32::from(size) * u32::from(self.position)).div_ceil(u32::from(OPEN)) as u16
    }
}

impl App {
    pub(super) fn change_explorer_visibility(&mut self, now: Instant) {
        self.panel_visibility
            .explorer
            .set_visible(!self.settings.preferences.hide_explorer, now);
    }

    /// Wakes the bar on pointer activity and restarts its five-second countdown.
    pub(super) fn touch_menu(&mut self, now: Instant) {
        let panels = &mut self.panel_visibility;
        panels.menu_hide_at = self
            .settings
            .preferences
            .auto_hide_menu
            .then_some(now + MENU_IDLE);
        panels.menu.set_visible(true, now);
    }

    pub(crate) fn explorer_extent(&self, size: u16) -> u16 {
        self.panel_visibility.explorer.cells(size)
    }

    pub(crate) fn menu_height(&self, size: u16) -> u16 {
        if matches!(self.overlay, Overlay::Menu { .. }) {
            size
        } else {
            self.panel_visibility.menu.cells(size)
        }
    }

    /// Advances the transitions and reports whether the layout needs redrawing.
    pub(crate) fn update_panel_visibility(&mut self, now: Instant) -> bool {
        let panels = &mut self.panel_visibility;
        let expired = panels.menu_hide_at.is_some_and(|deadline| now >= deadline);
        if expired {
            panels.menu_hide_at = None;
            panels.menu.set_visible(false, now);
            if matches!(self.overlay, Overlay::Menu { .. }) {
                self.overlay = Overlay::None;
            }
        }
        let changed = expired | panels.explorer.advance(now) | panels.menu.advance(now);
        if changed {
            self.reveal_editor_cursors();
        }
        changed
    }

    /// Returns the next animation frame or idle timeout, whichever comes first.
    pub(crate) fn panel_visibility_deadline(&self, now: Instant) -> Option<Instant> {
        let panels = &self.panel_visibility;
        let animating = panels.explorer.motion.is_some() || panels.menu.motion.is_some();
        [
            animating.then_some(now + FRAME_INTERVAL),
            panels.menu_hide_at,
        ]
        .into_iter()
        .flatten()
        .min()
    }
}
