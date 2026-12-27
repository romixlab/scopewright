//! What the clipboard holds, for a paste on the Data page.

use std::path::PathBuf;
use std::sync::Arc;

/// What a paste brings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pasted {
    /// Files copied in a file manager.
    Files(Vec<PathBuf>),
    /// A text, such as the cells of a spreadsheet.
    Text(String),
    /// A picture, as the bytes of a PNG file.
    Picture(Vec<u8>),
}

/// Where a paste comes from.
pub trait Clipboard: Send + Sync {
    /// Reads what it holds; `text` is what the window told of it already. It may wait for the program that filled it.
    ///
    /// # Errors
    ///
    /// Why nothing can be pasted, in words.
    fn read(&self, text: Option<String>) -> Result<Pasted, String>;
}

/// The clipboard of this PC; a browser gives a page only the text its window tells of.
pub(super) fn own() -> Option<Arc<dyn Clipboard>> {
    #[cfg(not(target_arch = "wasm32"))]
    return Some(Arc::new(system::System));
    #[cfg(target_arch = "wasm32")]
    None
}

#[cfg(not(target_arch = "wasm32"))]
mod system {
    use super::{Clipboard, Pasted};
    use arboard::{Error, ImageData};
    use png::{BitDepth, ColorType, Encoder};
    use std::path::PathBuf;

    /// The clipboard of the system.
    pub(super) struct System;

    impl Clipboard for System {
        fn read(&self, text: Option<String>) -> Result<Pasted, String> {
            let mut held = match arboard::Clipboard::new() {
                Ok(held) => held,
                // what the window told is there all the same
                Err(error) => return text.map(Pasted::Text).ok_or_else(|| error.to_string()),
            };
            let files = held.get().file_list().unwrap_or_default();
            if are_told(&files, text.as_deref()) {
                return Ok(Pasted::Files(files));
            }
            // before a picture: a spreadsheet gives its cells as both
            let text = text.or_else(|| held.get_text().ok()).filter(|text| !text.trim().is_empty());
            if let Some(text) = text {
                return Ok(Pasted::Text(text));
            }
            match held.get_image() {
                Ok(picture) => as_png(&picture).map(Pasted::Picture),
                Err(Error::ContentNotAvailable) => Err("the clipboard holds no text, no picture and no file".to_owned()),
                Err(error) => Err(error.to_string()),
            }
        }
    }

    /// Whether `files` are what was copied last. On Wayland the window reads another clipboard than this one, which may still
    /// hold files copied earlier; a file manager puts the names into the text too.
    fn are_told(files: &[PathBuf], text: Option<&str>) -> bool {
        let is_named = |text: &str, file: &PathBuf| {
            let name = file.file_name().map(|name| name.to_string_lossy());
            // the text may be an address, which writes some characters another way
            name.is_some_and(|name| text.contains(&*name) || text.contains("file://"))
        };
        !files.is_empty() && text.is_none_or(|text| files.iter().all(|file| is_named(text, file)))
    }

    /// `picture` as the bytes of a PNG file.
    fn as_png(picture: &ImageData<'_>) -> Result<Vec<u8>, String> {
        let side = |pixels: usize| u32::try_from(pixels).map_err(|error| format!("the picture is too large: {error}"));
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, side(picture.width)?, side(picture.height)?);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let written = encoder.write_header().and_then(|mut writer| {
            writer.write_image_data(&picture.bytes)?;
            writer.finish()
        });
        written.map_err(|error| format!("the picture was not written as a PNG: {error}"))?;
        Ok(bytes)
    }

    #[cfg(test)]
    mod tests {
        use super::{are_told, as_png};
        use arboard::ImageData;
        use std::path::PathBuf;

        #[test]
        fn a_picture_is_kept_pixel_for_pixel() {
            let pixels: Vec<u8> = (0..24).collect();
            let picture = ImageData { width: 3, height: 2, bytes: pixels.clone().into() };
            let bytes = as_png(&picture).expect("a picture");
            let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().expect("a PNG");
            let mut read = vec![0; reader.output_buffer_size().expect("a small picture")];
            let frame = reader.next_frame(&mut read).expect("its pixels");
            assert_eq!((frame.width, frame.height, read), (3, 2, pixels));
            let short = ImageData { width: 3, height: 2, bytes: vec![0; 5].into() };
            assert!(as_png(&short).is_err(), "it holds fewer pixels than it says");
        }

        #[test]
        fn files_copied_before_the_text_are_not_pasted_for_it() {
            let files = [PathBuf::from("/data/run 1.csv")];
            assert!(are_told(&files, None));
            assert!(are_told(&files, Some("/data/run 1.csv")));
            assert!(are_told(&files, Some("file:///data/run%201.csv")));
            assert!(!are_told(&files, Some("level;gain\n1;2\n")));
            assert!(!are_told(&[], None));
        }
    }
}
