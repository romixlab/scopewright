//! The pixels of a decoded picture for the screen.

use egui::ColorImage;
use eventfull_picture::{Picture, PixelFormat};

/// `picture` for the screen; `None` for one that no still is decoded to.
pub fn image_of(picture: &Picture) -> Option<ColorImage> {
    let plane = picture.planes().first()?;
    let row = picture.width().checked_mul(picture.format().texel_bytes(0))?;
    if plane.stride != row {
        return None;
    }
    let size = [picture.width() as usize, picture.height() as usize];
    let pixels = plane.data.get(..(row as usize).checked_mul(picture.height() as usize)?)?;
    match picture.format() {
        PixelFormat::Gray => Some(ColorImage::from_gray(size, pixels)),
        PixelFormat::Rgb => Some(ColorImage::from_rgb(size, pixels)),
        PixelFormat::Rgba => Some(ColorImage::from_rgba_unmultiplied(size, pixels)),
        PixelFormat::I420 | PixelFormat::Nv12 => None,
    }
}
