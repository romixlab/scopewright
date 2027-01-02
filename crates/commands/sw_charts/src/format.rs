//! The formats of a picture.

use std::path::Path;

/// The format a chart is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Shapes and texts, for a page and the web.
    Svg,
    /// A page as large as the picture, with its font in it.
    Pdf,
    /// Dots.
    Png,
}

impl Format {
    /// The format the extension of `path` names, in any case; an SVG for a path without one, `None` for any other.
    pub fn of(path: &Path) -> Option<Self> {
        let Some(extension) = path.extension() else {
            return Some(Self::Svg);
        };
        let all = [Self::Svg, Self::Pdf, Self::Png];
        all.into_iter().find(|format| extension.eq_ignore_ascii_case(format.extension()))
    }

    /// Its extension, without the dot.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Pdf => "pdf",
            Self::Png => "png",
        }
    }
}
