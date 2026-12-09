//! Verifies the native image resolution and the workbench's cell diffs.

use icy_sixel::SixelImage;
use image::{Rgba, RgbaImage};
use ratatui::{
    buffer::Buffer,
    layout::{Rect, Size},
    style::Color,
};

use super::Sixel;

#[test]
fn keeps_one_pixel_details_when_the_image_fits_the_native_canvas() {
    let raster = RgbaImage::from_fn(1280, 720, |x, _| {
        if x % 2 == 0 {
            Rgba([0, 0, 0, 255])
        } else {
            Rgba([255, 255, 255, 255])
        }
    });
    let preview =
        Sixel::encode(&raster, Size::new(138, 39), Color::Rgb(18, 18, 18)).expect("encode pixels");
    assert_eq!(preview.cells, Size::new(128, 36));
    let data = preview
        .data
        .strip_prefix("\x1b7")
        .unwrap()
        .strip_suffix("\x1b8\x1b[C")
        .unwrap();
    let decoded = SixelImage::decode(data.as_bytes()).expect("valid Sixel");
    assert_eq!((decoded.width, decoded.height), (1280, 720));
    assert_eq!(
        &decoded.pixels[..12],
        &[0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255]
    );
}

#[test]
fn unchanged_images_do_not_retransmit_and_removed_images_clear_blank_cells() {
    let area = Rect::new(2, 2, 10, 8);
    let bounds = Rect::new(0, 0, 16, 12);
    let blank = Buffer::empty(bounds);
    let raster = RgbaImage::from_pixel(60, 80, Rgba([40, 90, 170, 255]));
    let image = Sixel::encode(&raster, Size::new(10, 8), Color::Rgb(18, 18, 18)).unwrap();
    let mut frame = blank.clone();
    image.draw(&mut frame, area);
    let diff = blank.diff(&frame);
    assert_eq!(diff.len(), 1);
    assert_eq!((diff[0].0, diff[0].1), (4, 4));
    assert!(diff[0].2.symbol().contains("\x1bP"));

    let mut redraw = blank.clone();
    image.draw(&mut redraw, area);
    assert!(frame.diff(&redraw).is_empty());
    let cleared = redraw.diff(&blank);
    assert_eq!(cleared.len(), 6 * 4);
    assert!(cleared.iter().all(|(_, _, cell)| cell.symbol() == " "));
}
