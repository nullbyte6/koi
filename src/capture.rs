//! Takes the picture of the screen that the model looks at.

use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use ollama_rs::generation::images::Image;
use xcap::{Monitor, XCapError};

/// Longest side of the picture sent to the model, in pixels.
const MAX_PICTURE_SIDE: u32 = 1920;

/// Captures the main screen as a PNG image, shrunk if it is very large.
///
/// The picture only exists in memory.
pub fn main_screen() -> Result<Image, String> {
    let monitor: Monitor = Monitor::all()
        .map_err(|error: XCapError| error.to_string())?
        .into_iter()
        .find(|monitor: &Monitor| monitor.is_primary().unwrap_or(false))
        .ok_or("the main screen was not found")?;
    let picture: DynamicImage = DynamicImage::ImageRgba8(
        monitor
            .capture_image()
            .map_err(|error: XCapError| error.to_string())?,
    );
    encode(picture)
}

/// Turns a picture into the PNG that the model receives, shrunk if it is very large.
pub fn encode(mut picture: DynamicImage) -> Result<Image, String> {
    if picture.width().max(picture.height()) > MAX_PICTURE_SIDE {
        picture = picture.resize(MAX_PICTURE_SIDE, MAX_PICTURE_SIDE, FilterType::Triangle);
    }
    let mut png: Cursor<Vec<u8>> = Cursor::new(Vec::new());
    picture
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|error: image::ImageError| error.to_string())?;
    Ok(Image::from_base64(STANDARD.encode(png.into_inner())))
}
