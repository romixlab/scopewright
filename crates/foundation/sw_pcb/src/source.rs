//! The text of a file, and where in it something stands.

use crate::error::{File, PcbError, Why};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::ops::Range;

/// Most bytes of a snapshot. A board of 350 parts takes 180 kB.
pub const BOARD_BYTES_MAX: usize = 4 << 20;
/// Most bytes of a picture file, which a person writes.
pub const PICTURE_BYTES_MAX: usize = 256 << 10;
/// The version of both layouts.
const FORMAT: u32 = 1;

/// The text of one of the two files.
#[derive(Clone, Copy)]
pub(crate) struct Source<'a> {
    file: File,
    text: &'a str,
}

/// The version of a layout, whatever else the file holds.
#[derive(Deserialize)]
struct Head {
    format: u32,
}

impl<'a> Source<'a> {
    pub(crate) fn new(file: File, text: &'a str) -> Result<Self, PcbError> {
        let bytes_max = match file {
            File::Board => BOARD_BYTES_MAX,
            File::Picture => PICTURE_BYTES_MAX,
        };
        if text.len() > bytes_max {
            return Err(PcbError { file, line: None, why: Why::TooLong { bytes_max } });
        }
        Ok(Self { file, text })
    }

    /// The file as a `T`. A file of another version is refused for that, whatever else is new in it.
    pub(crate) fn parse<T: DeserializeOwned>(&self) -> Result<T, PcbError> {
        let head = toml::from_str::<Head>(self.text).map_err(|why| self.toml(why))?;
        if head.format != FORMAT {
            return Err(PcbError {
                file: self.file,
                line: None,
                why: Why::Format { met: head.format },
            });
        }
        toml::from_str(self.text).map_err(|why| self.toml(why))
    }

    fn toml(&self, why: toml::de::Error) -> PcbError {
        let line = why.span().map(|span| self.line(&span));
        PcbError { file: self.file, line, why: Why::Toml(why) }
    }

    /// The error `why` about what stands at `span`.
    pub(crate) fn refuse(&self, span: &Range<usize>, why: Why) -> PcbError {
        PcbError { file: self.file, line: Some(self.line(span)), why }
    }

    /// Refuses more than `most` of `what`.
    pub(crate) fn at_most(&self, there: usize, most: usize, what: &'static str) -> Result<(), PcbError> {
        if there > most {
            return Err(PcbError { file: self.file, line: None, why: Why::TooMany { what, most } });
        }
        Ok(())
    }

    fn line(&self, span: &Range<usize>) -> u32 {
        let before = self.text.as_bytes().iter().take(span.start);
        let ends = before.filter(|byte| **byte == b'\n').count();
        u32::try_from(ends).unwrap_or(u32::MAX).saturating_add(1)
    }
}
