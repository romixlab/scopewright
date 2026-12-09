//! A layout and its file: the widgets with their sources by role, and the arrangement the app shell keeps.

use core::fmt;
use serde::{Deserialize, Serialize};
use ww_si::Bytes;

/// Most widgets in one layout.
pub const WIDGETS_MAX: usize = 256;
/// Largest layout file read.
pub const FILE_MAX: Bytes<u32> = Bytes::new(1 << 20);
/// What a layout file says it is.
const FORMAT: &str = "scopewright-layout";
/// The version of the layout file written; a reader takes this one and older ones.
const VERSION: u32 = 1;

/// Where a widget takes its data from: a path in the API of the device or tape under a role.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// The role: "PW-1", "tape-2".
    pub role: String,
    /// The path in the device's API: "uart\[0\]", "plug.pd".
    pub path: String,
}

/// A widget of a layout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Widget {
    /// The kind of widget: "timeline", "terminal", "inspector".
    pub kind: String,
    /// The source it is bound to.
    #[serde(default)]
    pub source: Option<Source>,
    /// Which of the widgets of this kind and source, from 0.
    #[serde(default)]
    pub instance: u16,
}

/// A layout: its widgets and the arrangement of windows, tiles and panels as the app shell writes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// The widgets, at most [WIDGETS_MAX].
    #[serde(default)]
    pub widgets: Vec<Widget>,
    /// The app shell's arrangement; only the shell reads it.
    #[serde(default)]
    pub shell: serde_json::Value,
}

/// A layout file: what it is, its version and the layout.
#[derive(Serialize, Deserialize)]
struct File<L> {
    format: String,
    version: u32,
    #[serde(flatten)]
    layout: L,
}

/// Why bytes are no layout.
#[derive(Debug)]
pub enum FormatError {
    /// The file is larger than [FILE_MAX].
    TooBig,
    /// The file is no JSON of a layout.
    Json(serde_json::Error),
    /// The file is no Scopewright layout.
    NotALayout,
    /// A newer Scopewright wrote the file.
    Newer {
        /// The file's version.
        version: u32,
    },
    /// The layout has more than [WIDGETS_MAX] widgets.
    TooManyWidgets,
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooBig => write!(f, "a layout file has at most {} bytes", FILE_MAX.get()),
            Self::Json(e) => write!(f, "not a layout: {e}"),
            Self::NotALayout => f.write_str("not a Scopewright layout"),
            Self::Newer { version } => write!(f, "layout version {version} is newer than {VERSION}"),
            Self::TooManyWidgets => write!(f, "a layout has at most {WIDGETS_MAX} widgets"),
        }
    }
}

impl core::error::Error for FormatError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            _ => None,
        }
    }
}

impl Layout {
    /// The layout in `file`, the bytes of a layout file.
    ///
    /// # Errors
    ///
    /// [FormatError] for bytes that are no layout file this version reads.
    pub fn parse(file: &[u8]) -> Result<Self, FormatError> {
        if u32::try_from(file.len()).map_or(true, |size| Bytes::new(size) > FILE_MAX) {
            return Err(FormatError::TooBig);
        }
        let file: File<Self> = serde_json::from_slice(file).map_err(FormatError::Json)?;
        if file.format != FORMAT {
            return Err(FormatError::NotALayout);
        }
        if file.version > VERSION {
            return Err(FormatError::Newer { version: file.version });
        }
        if file.layout.widgets.len() > WIDGETS_MAX {
            return Err(FormatError::TooManyWidgets);
        }
        Ok(file.layout)
    }

    /// The layout as a file.
    ///
    /// # Errors
    ///
    /// [FormatError::Json] when the shell's arrangement does not serialize.
    pub fn to_bytes(&self) -> Result<Vec<u8>, FormatError> {
        let file = File { format: FORMAT.to_owned(), version: VERSION, layout: self };
        serde_json::to_vec_pretty(&file).map_err(FormatError::Json)
    }
}

#[cfg(test)]
mod tests {
    use super::{FormatError, Layout, Source, Widget};

    #[test]
    fn a_layout_reads_back_as_written() {
        let widget = Widget {
            kind: "terminal".to_owned(),
            source: Some(Source { role: "PW-1".to_owned(), path: "uart[0]".to_owned() }),
            instance: 0,
        };
        let layout = Layout {
            widgets: vec![widget],
            shell: serde_json::json!({"tiles": [1, 2]}),
        };
        let bytes = layout.to_bytes().expect("it serializes");
        assert_eq!(Layout::parse(&bytes).expect("it parses"), layout);
    }

    #[test]
    fn other_files_are_no_layout() {
        assert!(matches!(Layout::parse(b"{\"format\":\"x\",\"version\":1}"), Err(FormatError::NotALayout)));
        let newer = b"{\"format\":\"scopewright-layout\",\"version\":9}";
        assert!(matches!(Layout::parse(newer), Err(FormatError::Newer { version: 9 })));
        assert!(matches!(Layout::parse(b"not json"), Err(FormatError::Json(_))));
        let unknown = b"{\"format\":\"scopewright-layout\",\"version\":1,\"later\":true}";
        assert!(Layout::parse(unknown).is_ok(), "a reader takes fields it does not know");
    }
}
