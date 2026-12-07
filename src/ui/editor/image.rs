//! Paints a fitted image in an editor pane using true-color terminal cells.
//!
//! Two square samples share a character cell, whose foreground paints the
//! upper half and whose background paints the lower half. No terminal
//! graphics extensions are needed.

use ::image::Rgba;
use ratatui::{layout::Rect, style::Color};

use crate::{
    app::{ImageState, ImageTab},
    i18n::{Language, Message},
    ui::{UiFrame, label, row},
};

pub(super) fn draw(
    frame: &mut UiFrame<'_, '_>,
    tab: &mut ImageTab,
    area: Rect,
    slot: usize,
    language: Language,
) {
    if area.is_empty() {
        return;
    }
    let palette = frame.palette;
    let base = palette.canvas();
    let preview = match &mut tab.state {
        ImageState::Ready(preview) => preview,
        ImageState::Pending => {
            label(
                frame,
                row(area, 0),
                &language.text("image-loading"),
                base.fg(palette.muted),
            );
            return;
        }
        ImageState::Failed(error) => {
            label(
                frame,
                row(area, 0),
                &language.text("image-open-error"),
                base.fg(palette.warning),
            );
            label(
                frame,
                row(area, 1),
                &error.to_string(),
                base.fg(palette.muted),
            );
            return;
        }
    };

    let pixels = preview.fit(slot, u32::from(area.width), u32::from(area.height) * 2);
    let left = area.x + (area.width - pixels.width() as u16) / 2;
    let height = pixels.height().div_ceil(2) as u16;
    let top = area.y + (area.height - height) / 2;
    for y in 0..height {
        for x in 0..pixels.width() as u16 {
            let matte = if (x / 4 + y / 2) % 2 == 0 {
                palette.background
            } else {
                palette.bar
            };
            let pixel_x = u32::from(x);
            let pixel_y = u32::from(y) * 2;
            let upper = composite(pixels.get_pixel(pixel_x, pixel_y), matte);
            let lower = pixels
                .get_pixel_checked(pixel_x, pixel_y + 1)
                .map_or(palette.background, |pixel| composite(pixel, matte));
            frame.buffer_mut()[(left + x, top + y)]
                .set_symbol("▀")
                .set_fg(upper)
                .set_bg(lower);
        }
    }
}

/// Shows dimensions and format in place of text caret information.
pub(in crate::ui) fn status(tab: &ImageTab, language: Language) -> String {
    match &tab.state {
        ImageState::Ready(preview) => Message::new("status-image-info")
            .with("format", preview.format)
            .with("width", preview.dimensions.0)
            .with("height", preview.dimensions.1)
            .render(language)
            .into_owned(),
        ImageState::Pending => language.text("image-loading").into_owned(),
        ImageState::Failed(_) => language.text("image-open-error").into_owned(),
    }
}

fn composite(pixel: &Rgba<u8>, matte: Color) -> Color {
    let [r, g, b, alpha] = pixel.0;
    let Color::Rgb(back_r, back_g, back_b) = matte else {
        return Color::Rgb(r, g, b);
    };
    let alpha = u16::from(alpha);
    let blend = |front: u8, back: u8| {
        ((u16::from(front) * alpha + u16::from(back) * (255 - alpha) + 127) / 255) as u8
    };
    Color::Rgb(blend(r, back_r), blend(g, back_g), blend(b, back_b))
}
