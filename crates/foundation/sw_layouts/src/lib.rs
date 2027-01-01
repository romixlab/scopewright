//! Layout files: save, load, export; roles bound to sources, pinned to a device where the person chooses.
//!
//! A [Layout] is the widgets with their sources by role, the roles a person named or pinned ([NamedRole]), and the
//! arrangement of windows, tiles and panels that the app shell writes and only it reads. [Current] is the layout
//! loaded now. The [Shelf] keeps the saved layouts, one file each in the folder of saved layouts
//! ([sw_paths::Folders::saved_layouts]); the web has no folder for one. A [LayoutName] is a file name and never names
//! another path.
//!
//! [text] is a layout as KDL, which a person and a program read and change.
//!
//! [tiles] is where the open tiles are, as values: what a step of an arrangement makes of them, and which tiles it reaches.

mod current;
mod layout;
mod name;
mod shelf;
pub mod text;
pub mod tiles;

pub use current::Current;
pub use layout::{
    Arrangement, Channel, FILE_MAX, FormatError, Kept, Layout, NamedRole, ROLES_MAX, SERIAL_MAX, Source, WIDGETS_MAX, Widget, readable,
};
pub use name::{LayoutName, NameError};
pub use shelf::{EXTENSION, Shelf};

use core::fmt;
// The edge of the crate map that the docs name; the folders come from the caller.
use sw_paths as _;

/// Why a layout command failed.
#[derive(Debug)]
pub enum LayoutsError {
    /// The name is no layout name.
    Name(NameError),
    /// No saved layout of that name.
    Unknown,
    /// A layout or a file of that name exists.
    Exists,
    /// As many layouts or widgets as fit.
    TooMany {
        /// The most there may be.
        max: usize,
    },
    /// The app has no widget of that kind.
    UnknownKind,
    /// The current layout has no such widget.
    UnknownWidget,
    /// A file could not be read or written.
    Io(std::io::Error),
    /// A file is no layout.
    Format(FormatError),
}

impl fmt::Display for LayoutsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(e) => e.fmt(f),
            Self::Unknown => f.write_str("no layout of that name"),
            Self::Exists => f.write_str("a layout or a file of that name exists"),
            Self::TooMany { max } => write!(f, "at most {max}"),
            Self::UnknownKind => f.write_str("no widget of that kind"),
            Self::UnknownWidget => f.write_str("no such widget in the layout"),
            Self::Io(e) => write!(f, "layout file: {e}"),
            Self::Format(e) => e.fmt(f),
        }
    }
}

impl core::error::Error for LayoutsError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Name(e) => Some(e),
            Self::Io(e) => Some(e),
            Self::Format(e) => Some(e),
            _ => None,
        }
    }
}
