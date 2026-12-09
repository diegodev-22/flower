//! Renders pixel-resolution previews on Windows Terminal using Sixel.
//!
//! Windows Terminal's Sixel canvas uses virtual 10 × 20 pixel cells,
//! independent of the zoom or font size. Encoding is done on a worker and
//! cached per pane so ordinary workbench redraws do not retransmit images.

use std::{
    num::NonZeroU16,
    sync::{
        Arc, Weak,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

use icy_sixel::{EncodeOptions, sixel_encode};
use image::{
    Rgba, RgbaImage,
    imageops::{FilterType, overlay, resize},
};
use ratatui::{
    buffer::{Buffer, CellDiffOption},
    layout::{Rect, Size},
    style::{Color, Style},
};

use crate::{app::EditorSide, i18n::Language, ui::ImageTarget};

const CELL_WIDTH: u32 = 10;
const CELL_HEIGHT: u32 = 20;
const MAX_PIXEL_WIDTH: u32 = 3840;
const MAX_PIXEL_HEIGHT: u32 = 2160;

/// Native rendering is opt-in for terminals known to have a Sixel canvas.
#[derive(Default)]
pub(super) struct SixelImages {
    enabled: bool,
    panes: [Option<EncodedView>; 2],
    job: Option<EncodeJob>,
}

impl SixelImages {
    pub(super) fn for_terminal() -> Self {
        Self {
            // ConPTY does not reliably pass capability-query replies to console
            // apps. Windows Terminal sets WT_SESSION for its child shells.
            enabled: std::env::var_os("WT_SESSION").is_some_and(|id| !id.is_empty())
                && std::env::var_os("TMUX").is_none()
                && std::env::var_os("STY").is_none(),
            ..Self::default()
        }
    }

    pub(super) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Installs one completed raster. Drawn views only use exact request matches.
    pub(super) fn poll(&mut self) -> bool {
        let Some(job) = &self.job else { return false };
        let encoded = match job.receiver.try_recv() {
            Ok(encoded) => encoded,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => None,
        };
        if let Some(job) = self.job.take() {
            self.panes[job.slot] = Some(EncodedView {
                key: job.key,
                encoded,
            });
        }
        true
    }

    /// Records native images in the terminal diff after the text UI is laid out.
    pub(super) fn draw(&mut self, buffer: &mut Buffer, views: &[ImageTarget], language: Language) {
        for view in views.iter().filter(|view| !view.area.is_empty()) {
            let slot = usize::from(view.side == EditorSide::Secondary);
            let key = RenderKey::new(view);
            if let Some(cached) = self.panes[slot]
                .as_ref()
                .filter(|cached| cached.key.matches(&key))
            {
                if let Some(image) = &cached.encoded {
                    image.draw(buffer, view.area);
                } else {
                    image_message(buffer, view, language, "image-open-error");
                }
                continue;
            }
            if self.job.is_none() {
                match EncodeJob::start(slot, key, Arc::clone(&view.raster)) {
                    Ok(job) => self.job = Some(job),
                    Err(key) => {
                        self.panes[slot] = Some(EncodedView { key, encoded: None });
                        image_message(buffer, view, language, "image-open-error");
                        continue;
                    }
                }
            }
            image_message(buffer, view, language, "image-loading");
        }
    }
}

fn image_message(
    buffer: &mut Buffer,
    view: &ImageTarget,
    language: Language,
    message: &'static str,
) {
    buffer.set_stringn(
        view.area.x,
        view.area.y,
        language.text(message),
        usize::from(view.area.width),
        Style::default(),
    );
}

struct RenderKey {
    source: Weak<RgbaImage>,
    size: Size,
    background: Color,
}

impl RenderKey {
    fn new(view: &ImageTarget) -> Self {
        Self {
            source: Arc::downgrade(&view.raster),
            size: Size::new(view.area.width, view.area.height),
            background: view.background,
        }
    }

    fn matches(&self, other: &Self) -> bool {
        self.source.ptr_eq(&other.source)
            && self.size == other.size
            && self.background == other.background
    }
}

struct EncodedView {
    key: RenderKey,
    encoded: Option<Sixel>,
}

struct EncodeJob {
    slot: usize,
    key: RenderKey,
    receiver: Receiver<Option<Sixel>>,
}

impl EncodeJob {
    fn start(slot: usize, key: RenderKey, raster: Arc<RgbaImage>) -> Result<Self, RenderKey> {
        let (send, receiver) = mpsc::channel();
        let size = key.size;
        let background = key.background;
        match thread::Builder::new()
            .name("flower-sixel".into())
            .spawn(move || {
                let _ = send.send(Sixel::encode(&raster, size, background));
            }) {
            Ok(_) => Ok(Self {
                slot,
                key,
                receiver,
            }),
            Err(_) => Err(key),
        }
    }
}

struct Sixel {
    cells: Size,
    data: String,
}

impl Sixel {
    fn encode(raster: &RgbaImage, area: Size, background: Color) -> Option<Self> {
        let Color::Rgb(r, g, b) = background else {
            return None;
        };
        let (width, height) = raster.dimensions();
        let max_width = (u32::from(area.width) * CELL_WIDTH).min(MAX_PIXEL_WIDTH);
        let max_height = (u32::from(area.height) * CELL_HEIGHT).min(MAX_PIXEL_HEIGHT);
        let scale = (f64::from(max_width) / f64::from(width))
            .min(f64::from(max_height) / f64::from(height))
            .min(1.0);
        let pixel_width = (f64::from(width) * scale).round().max(1.0) as u32;
        let pixel_height = (f64::from(height) * scale).round().max(1.0) as u32;
        let scaled = ((pixel_width, pixel_height) != (width, height))
            .then(|| resize(raster, pixel_width, pixel_height, FilterType::Lanczos3));
        let pixels = scaled.as_ref().unwrap_or(raster);
        let columns = pixel_width.div_ceil(CELL_WIDTH);
        let rows = pixel_height.div_ceil(CELL_HEIGHT);
        // A full-cell backdrop covers any pixels from a previous image in the
        // same cells, including the edges and any transparent source pixels.
        let mut canvas = RgbaImage::from_pixel(
            columns * CELL_WIDTH,
            rows * CELL_HEIGHT,
            Rgba([r, g, b, 255]),
        );
        overlay(
            &mut canvas,
            pixels,
            i64::from((columns * CELL_WIDTH - pixel_width) / 2),
            i64::from((rows * CELL_HEIGHT - pixel_height) / 2),
        );
        let options = EncodeOptions {
            diffusion: 0.5,
            ..EncodeOptions::default()
        };
        let data = sixel_encode(
            canvas.as_raw(),
            canvas.width() as usize,
            canvas.height() as usize,
            &options,
        )
        .ok()?;
        Some(Self {
            cells: Size::new(columns as u16, rows as u16),
            // Sixel can move the cursor down. Restore it and advance the one
            // cell that the text backend accounts for after printing a symbol.
            data: format!("\x1b7{data}\x1b8\x1b[C"),
        })
    }

    fn draw(&self, buffer: &mut Buffer, area: Rect) {
        let x = area.x + (area.width - self.cells.width) / 2;
        let y = area.y + (area.height - self.cells.height) / 2;
        for row in y..y + self.cells.height {
            for column in x..x + self.cells.width {
                buffer[(column, row)].set_diff_option(CellDiffOption::Skip);
            }
        }
        // When a pane changes, its former Skip cells differ from its new text
        // cells even where both hold spaces, so Ratatui clears the old bitmap.
        buffer[(x, y)]
            .set_symbol(&self.data)
            .set_diff_option(CellDiffOption::ForcedWidth(NonZeroU16::MIN));
    }
}

#[cfg(test)]
#[path = "../../tests/unit/terminal/graphics.rs"]
mod tests;
