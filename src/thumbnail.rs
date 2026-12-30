//! Reduced copies of the attached pictures, shown in the window and saved with the chats.

use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::{DynamicImage, ImageFormat, RgbaImage};
use ollama_rs::generation::images::Image;
use slint::{Rgba8Pixel, SharedPixelBuffer};

/// Longest side of a thumbnail, in pixels.
const THUMBNAIL_SIDE: u32 = 1280;

/// The thumbnail of a picture that goes to the model.
pub fn of(picture: &Image) -> Option<slint::Image> {
    let mut decoded: DynamicImage = decode(picture.to_base64())?;
    if decoded.width().max(decoded.height()) > THUMBNAIL_SIDE {
        decoded = decoded.thumbnail(THUMBNAIL_SIDE, THUMBNAIL_SIDE);
    }
    Some(shown(&decoded.to_rgba8()))
}

/// A thumbnail as the text that a saved chat keeps.
pub fn saved(thumbnail: &slint::Image) -> Option<String> {
    let pixels: SharedPixelBuffer<Rgba8Pixel> = thumbnail.to_rgba8()?;
    let picture: RgbaImage =
        RgbaImage::from_raw(pixels.width(), pixels.height(), pixels.as_bytes().to_vec())?;
    let mut png: Cursor<Vec<u8>> = Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(STANDARD.encode(png.into_inner()))
}

/// The thumbnail that a saved chat kept.
pub fn restored(saved: &str) -> Option<slint::Image> {
    decode(saved).map(|picture: DynamicImage| shown(&picture.to_rgba8()))
}

/// Reads a picture written in base64.
fn decode(base64: &str) -> Option<DynamicImage> {
    let bytes: Vec<u8> = STANDARD.decode(base64).ok()?;
    image::load_from_memory(&bytes).ok()
}

/// Hands the pixels of a picture to the window.
fn shown(picture: &RgbaImage) -> slint::Image {
    slint::Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        picture.as_raw(),
        picture.width(),
        picture.height(),
    ))
}
