//! Decodes bounded raster images and prepares samples for terminal cells.
//!
//! The decoder runs off the UI thread. A reduced raster is retained for each
//! open image; the original dimensions are kept separately for the viewer.

use std::{
    fs::{self, File},
    io::{self, Cursor, Read},
    path::Path,
    sync::Arc,
};

use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage,
    imageops::{FilterType, resize},
};

pub(crate) const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_IMAGE_SIDE: u32 = 16_384;
const MAX_IMAGE_PIXELS: u64 = 24_000_000;
const MAX_DECODE_BYTES: u64 = 128 * 1024 * 1024;
const RASTER_SIDE: u32 = 4096;

/// Checks the filename without opening ordinary text files as images.
pub(crate) fn supports_path(path: &Path) -> bool {
    ImageFormat::from_path(path).is_ok_and(|format| format_name(format).is_some())
}

fn format_name(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Png => Some("PNG"),
        ImageFormat::Jpeg => Some("JPEG"),
        ImageFormat::Gif => Some("GIF"),
        ImageFormat::WebP => Some("WebP"),
        ImageFormat::Bmp => Some("BMP"),
        ImageFormat::Ico => Some("ICO"),
        _ => None,
    }
}

/// A decoded image, with one scaled sample cache per view when split.
pub(crate) struct ImagePreview {
    pub(crate) format: &'static str,
    pub(crate) dimensions: (u32, u32),
    pub(crate) raster: Arc<RgbaImage>,
    scaled: [Option<RgbaImage>; 2],
}

impl ImagePreview {
    /// Reads a supported image and applies the orientation recorded in its metadata.
    ///
    /// # Errors
    ///
    /// Returns an error for unreadable, malformed, or unsupported images and
    /// images that exceed the encoded or decoded size limits.
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a regular file",
            ));
        }
        if metadata.len() > MAX_IMAGE_BYTES {
            return Err(io::Error::other("Image exceeds the 64 MiB file limit"));
        }
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_IMAGE_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_IMAGE_BYTES {
            return Err(io::Error::other("Image exceeds the 64 MiB file limit"));
        }

        let format = image::guess_format(&bytes).map_err(invalid_image)?;
        let name = format_name(format).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Unsupported image format")
        })?;
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = Limits::default();
        limits.max_image_width = Some(MAX_IMAGE_SIDE);
        limits.max_image_height = Some(MAX_IMAGE_SIDE);
        limits.max_alloc = Some(MAX_DECODE_BYTES);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(invalid_image)?;
        let (width, height) = decoder.dimensions();
        if width == 0
            || height == 0
            || width > MAX_IMAGE_SIDE
            || height > MAX_IMAGE_SIDE
            || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
            || decoder.total_bytes() > MAX_DECODE_BYTES
        {
            return Err(io::Error::other(
                "Image dimensions exceed the preview limit",
            ));
        }
        let orientation = decoder.orientation().map_err(invalid_image)?;
        let mut decoded = DynamicImage::from_decoder(decoder).map_err(invalid_image)?;
        decoded.apply_orientation(orientation);
        let dimensions = (decoded.width(), decoded.height());
        let raster = if decoded.width().max(decoded.height()) > RASTER_SIDE {
            decoded
                .resize(RASTER_SIDE, RASTER_SIDE, FilterType::Triangle)
                .into_rgba8()
        } else {
            decoded.into_rgba8()
        };
        Ok(Self {
            format: name,
            dimensions,
            raster: Arc::new(raster),
            scaled: Default::default(),
        })
    }

    /// Fits the preview into a nonempty rectangle measured in square samples.
    pub(crate) fn fit(&mut self, slot: usize, width: u32, height: u32) -> &RgbaImage {
        let (original_width, original_height) = self.dimensions;
        let scale = (f64::from(width.min(RASTER_SIDE)) / f64::from(original_width))
            .min(f64::from(height.min(RASTER_SIDE)) / f64::from(original_height));
        let width = (f64::from(original_width) * scale).round().max(1.0) as u32;
        let height = (f64::from(original_height) * scale).round().max(1.0) as u32;
        let cache = &mut self.scaled[slot];
        if cache
            .as_ref()
            .is_some_and(|pixels| pixels.dimensions() != (width, height))
        {
            *cache = None;
        }
        cache.get_or_insert_with(|| {
            resize(self.raster.as_ref(), width, height, FilterType::Triangle)
        })
    }
}

fn invalid_image(error: image::ImageError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
