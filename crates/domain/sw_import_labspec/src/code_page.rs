//! The characters of texts.

use std::fmt;

use encoding_rs::{Encoding, WINDOWS_1251, WINDOWS_1252};
use exact_units::Bytes;

/// The Windows code page the texts of a file are in. The file does not name it: it is that of the PC which wrote it.
///
/// Letters without accents, digits, `µ`, `°` and `±` are the same in both. [Spectrum::undecided](crate::Spectrum) counts
/// the others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CodePage {
    /// Cyrillic.
    Windows1251,
    /// Western European.
    #[default]
    Windows1252,
}

impl CodePage {
    /// The text `bytes` are.
    pub(crate) fn text(self, bytes: &[u8]) -> String {
        decoded(self.encoding(), bytes)
    }

    fn encoding(self) -> &'static Encoding {
        match self {
            Self::Windows1251 => WINDOWS_1251,
            Self::Windows1252 => WINDOWS_1252,
        }
    }
}

impl fmt::Display for CodePage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.encoding().name())
    }
}

fn decoded(encoding: &'static Encoding, bytes: &[u8]) -> String {
    encoding.decode_without_bom_handling(bytes).0.into_owned()
}

/// How many of `bytes` are another character in the other code page.
pub(crate) fn undecided(bytes: &[u8]) -> Bytes<u64> {
    let differs = |byte: &&u8| {
        let one = std::slice::from_ref(*byte);
        !byte.is_ascii() && decoded(WINDOWS_1251, one) != decoded(WINDOWS_1252, one)
    };
    Bytes::new(bytes.iter().filter(differs).count() as u64)
}
