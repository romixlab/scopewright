//! A picture as an SVG with names on it (FILE-41): the shapes the app drew, the pixels of those that have none, and over them a
//! group for each tile, lane and control, which a page can light up and which says its name where the pointer is.
//!
//! - [cut] leaves of the shapes of a window what a picture of a part of it shows: no text that is hidden there stays in the file.
//! - [Raster] draws what has no shape once more, alone on a clear ground, with the renderer of the window.
//! - [svg_text] writes the file.

mod names;
#[cfg(not(target_arch = "wasm32"))]
mod raster;
mod veil;

pub use names::{Named, NamedKind};
#[cfg(not(target_arch = "wasm32"))]
pub use raster::Raster;
pub use veil::cut;

use egui::Rect;
use eventfull_export_picture::{Drawing, ExportError, PictureError, Pixels, write_svg};
use std::io::{Error, ErrorKind, Write};
use std::ops::ControlFlow;

/// What an SVG ends with: the names go before it.
const END: &[u8] = b"</svg>\n";

/// What goes over the shapes of an SVG.
#[derive(Clone, Debug, Default)]
pub struct OverSvg {
    /// The tiles, lanes and controls, in points of the picture.
    pub named: Vec<Named>,
    /// The places that are blank, in points of the picture.
    pub blank: Vec<Rect>,
}

/// Why there is no SVG.
#[derive(Debug)]
pub enum SvgError {
    /// It takes more bytes, shapes or points than it may.
    TooBig,
    /// The view was not laid out, in words.
    View(String),
    /// It was not drawn.
    Picture(PictureError),
    /// It was not written.
    Export(ExportError),
}

impl std::fmt::Display for SvgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooBig => f.write_str("the view holds more than an SVG takes; a PNG takes any"),
            Self::View(why) => f.write_str(why),
            Self::Picture(error) => write!(f, "the SVG was not drawn: {error}"),
            Self::Export(error) => write!(f, "the SVG was not written: {error}"),
        }
    }
}

impl std::error::Error for SvgError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::TooBig | Self::View(_) => None,
            Self::Picture(error) => Some(error),
            Self::Export(error) => Some(error),
        }
    }
}

impl From<PictureError> for SvgError {
    fn from(error: PictureError) -> Self {
        match error {
            PictureError::TooManyShapes | PictureError::TooManyPoints => Self::TooBig,
            other => Self::Picture(other),
        }
    }
}

impl From<Error> for SvgError {
    fn from(error: Error) -> Self {
        if error.kind() == ErrorKind::FileTooLarge {
            Self::TooBig
        } else {
            Self::Export(ExportError::Write(error))
        }
    }
}

/// The text of a file, which refuses what goes past its limit.
struct Bounded {
    bytes: Vec<u8>,
    bytes_max: usize,
}

impl Write for Bounded {
    fn write(&mut self, more: &[u8]) -> std::io::Result<usize> {
        if self.bytes.len().saturating_add(more.len()) > self.bytes_max {
            return Err(ErrorKind::FileTooLarge.into());
        }
        self.bytes.extend_from_slice(more);
        Ok(more.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `drawing` headed `title` as an SVG of at most `bytes_max` bytes, with `over` on top. `pixels` are those of the shapes that
/// [Drawing::take_raster] gave. Nothing of it names a file, a person or the PC, beyond what the app shows.
///
/// # Errors
///
/// When it takes more bytes, or its pixels are missing.
pub fn svg_text(
    drawing: &Drawing,
    pixels: Option<&Pixels>,
    (title, over): (&str, &OverSvg),
    bytes_max: usize,
) -> Result<Vec<u8>, SvgError> {
    let mut out = Bounded { bytes: Vec::new(), bytes_max };
    write_svg(&mut out, drawing, pixels, (title, &[]), &|_| ControlFlow::Continue(())).map_err(|error| match error {
        ExportError::Write(error) => SvgError::from(error),
        other => SvgError::Export(other),
    })?;
    if !out.bytes.ends_with(END) {
        return Err(Error::new(ErrorKind::InvalidData, "the shapes end in another way than an SVG does").into());
    }
    out.bytes.truncate(out.bytes.len() - END.len());
    names::write_blank(&mut out, &over.blank)?;
    names::write_named(&mut out, &over.named)?;
    out.write_all(END)?;
    Ok(out.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::{ClippedShape, text::FontDefinitions};
    use egui::{Color32, Shape, pos2, vec2};
    use eventfull_export_picture::PictureSize;

    /// A page of 100 by 50 points with a red square on white.
    fn page() -> Drawing {
        let size = PictureSize::new(vec2(100.0, 50.0), 1.0).expect("a size");
        let square = Shape::rect_filled(Rect::from_min_size(pos2(10.0, 10.0), vec2(20.0, 20.0)), 0.0, Color32::RED);
        let shapes = vec![ClippedShape::new(Rect::EVERYTHING, square)];
        Drawing::new(shapes, size, Color32::WHITE, &FontDefinitions::empty()).expect("one shape")
    }

    fn text(over: &OverSvg) -> String {
        let bytes = svg_text(&page(), None, ("Bench", over), 100_000).expect("written");
        String::from_utf8(bytes).expect("text")
    }

    #[test]
    fn the_names_lie_over_the_shapes_and_the_file_ends_as_an_svg() {
        let lane = Named::new(NamedKind::Lane, "I2C <1> & \"2\"", Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 20.0)));
        let tile = Named::new(NamedKind::Tile, "Timeline", Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0)));
        let over = OverSvg {
            named: vec![Named { inside: vec![lane], ..tile }],
            blank: Vec::new(),
        };
        let svg = text(&over);
        assert!(svg.ends_with("</svg>\n"), "{svg}");
        assert_eq!(svg.matches("</svg>").count(), 1, "{svg}");
        let square = svg.find("#ff0000").expect("the square");
        let tile = svg.find("class=\"sw-tile\"").expect("the tile");
        let lane = svg.find("class=\"sw-lane\"").expect("the lane");
        assert!(square < tile && tile < lane, "the lane is in the tile, and both are over the shapes: {svg}");
        assert!(svg.contains("aria-label=\"I2C &lt;1&gt; &amp; &quot;2&quot;\""), "{svg}");
        assert_eq!(svg.matches("<g ").count(), svg.matches("</g>").count(), "{svg}");
    }

    #[test]
    fn a_blank_place_is_covered_and_nothing_in_the_file_runs_or_leads_away() {
        let blank = vec![Rect::from_min_size(pos2(5.0, 5.0), vec2(30.0, 30.0))];
        let svg = text(&OverSvg { named: Vec::new(), blank });
        assert!(svg.contains("class=\"sw-blank\""), "{svg}");
        for never in ["<script", "<a ", "onload", "onclick", "file:", "<foreignObject"] {
            assert!(!svg.contains(never), "{never}: {svg}");
        }
    }

    #[test]
    fn a_file_past_its_limit_is_refused() {
        let over = OverSvg::default();
        assert!(matches!(svg_text(&page(), None, ("Bench", &over), 100), Err(SvgError::TooBig)));
        let whole = svg_text(&page(), None, ("Bench", &over), 100_000).expect("written").len();
        assert!(svg_text(&page(), None, ("Bench", &over), whole).is_ok(), "one that fits just so is written");
        assert!(matches!(svg_text(&page(), None, ("Bench", &over), whole - 1), Err(SvgError::TooBig)));
    }
}
