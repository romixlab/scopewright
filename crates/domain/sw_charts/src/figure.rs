//! A chart made from its description.

use serde_json::{Map, Value, json};
use ve_chart_doc::{DocError, Document, Made, Sources};

/// The dots of a PNG to the inch: those of print.
#[cfg(not(target_arch = "wasm32"))]
const PNG_DOTS: f32 = 300.0;

/// A chart made from its description, with what its numbers say.
#[derive(Debug)]
pub struct Figure {
    made: Made,
}

/// A chart drawn, as the bytes of a file.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub struct Picture {
    /// The file.
    pub bytes: Vec<u8>,
    /// How many names had no room in it.
    pub names_left_out: usize,
}

/// Why a chart was not drawn.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub enum FigureError {
    /// It has no room, or its looks are none.
    Doc(DocError),
    /// The format does not take it.
    Print(ve_chart_doc::print::PrintError),
}

#[cfg(not(target_arch = "wasm32"))]
impl std::fmt::Display for FigureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Doc(error) => error.fmt(f),
            Self::Print(error) => error.fmt(f),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::error::Error for FigureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Doc(error) => Some(error),
            Self::Print(error) => Some(error),
        }
    }
}

impl Figure {
    /// Reads the description `json` and makes its chart; `sources` gives the files it names.
    ///
    /// # Errors
    ///
    /// The field at fault, and why.
    pub fn read(json: &str, sources: &dyn Sources) -> Result<Self, DocError> {
        let made = Document::read(json)?.make(sources)?;
        Ok(Self { made })
    }

    /// Draws it in `format`.
    ///
    /// # Errors
    ///
    /// When it has no room in its size, or the format does not take it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn draw(&self, format: crate::Format) -> Result<Picture, FigureError> {
        use crate::Format;
        use ve_chart_doc::print::Fonts;
        let drawing = self.made.draw().map_err(FigureError::Doc)?;
        let bytes = match format {
            Format::Svg => Ok(drawing.svg().into_bytes()),
            Format::Pdf => Fonts::plex().and_then(|fonts| drawing.pdf(&fonts)),
            Format::Png => Fonts::plex().and_then(|fonts| drawing.png(PNG_DOTS, &fonts)),
        };
        Ok(Picture {
            bytes: bytes.map_err(FigureError::Print)?,
            names_left_out: drawing.names_left_out(),
        })
    }

    /// What was read from it as a JSON object, after the fields `first`, in at most `length_max` bytes: of its longest lists
    /// as many rows as fit, and how many were left out. `None` where even its single values do not fit.
    pub fn json(&self, first: &Map<String, Value>, length_max: usize) -> Option<String> {
        let mut read = self.made.read.clone();
        loop {
            let mut told = first.clone();
            told.insert("kind".to_owned(), json!(self.made.kind.name));
            told.insert("caption".to_owned(), json!(self.made.caption));
            told.insert("read".to_owned(), json!(read));
            told.insert("notes".to_owned(), json!(self.made.notes));
            told.insert("assumed".to_owned(), json!(self.made.assumed));
            let text = Value::Object(told).to_string();
            if text.len() <= length_max {
                return Some(text);
            }
            let longest = read.tables.iter_mut().max_by_key(|table| table.rows.len())?;
            let kept = longest.rows.len() / 2;
            if longest.rows.is_empty() {
                return None;
            }
            longest.left_out += longest.rows.len() - kept;
            longest.rows.truncate(kept);
        }
    }

    /// What was read from it, a line for each value and each row of a list.
    pub fn text(&self) -> String {
        self.made.read.text()
    }

    /// What its description left open, and what was taken for it.
    pub fn assumed(&self) -> &[String] {
        &self.made.assumed
    }

    /// Its title and where its numbers come from, for under the picture.
    pub fn caption(&self) -> &str {
        &self.made.caption
    }
}
