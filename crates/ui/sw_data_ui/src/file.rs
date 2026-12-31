//! A file open in a tile of the page: where it lies and where its bytes are read from.

use crate::open::name_of;
use std::fmt;
use std::sync::Arc;
use sw_api::sw_api_types::DataRefOwned;
use ww_si::Bytes;

/// Where the bytes of a file are read from, a part at a time.
pub trait FileSource: Send + Sync {
    /// At most `most` bytes from the byte `from` on, 0 the first; fewer at the end, none after it. It may wait for a
    /// disk. The error is a sentence for the person.
    ///
    /// A part far into a file may take as long as all parts before it: a project keeps a file in one piece that is
    /// read from its start. So a viewer asks for what it shows and no more.
    fn read(&self, from: Bytes<u64>, most: Bytes<u32>) -> Result<Vec<u8>, String>;

    /// The file of the same project that a text in this one names by the path `path`, such as the picture
    /// `setup/photo.jpg` of a note; `None` where the project has none. It never leads out of the project.
    fn beside(&self, _path: &str) -> Option<OpenFile> {
        None
    }
}

/// A file open in a tile; a clone is the same file.
#[derive(Clone)]
pub struct OpenFile {
    /// Where it lies.
    pub at: DataRefOwned,
    /// What its first bytes say it is, whatever its name ends in: `image/png`, `text/markdown`.
    pub media_type: String,
    /// How long it is.
    pub size: Bytes<u64>,
    /// Its bytes.
    pub source: Arc<dyn FileSource>,
}

impl OpenFile {
    /// Its name, as a tile's title shows it: `photo.jpg`.
    pub fn name(&self) -> String {
        name_of(&self.at)
    }
}

impl fmt::Debug for OpenFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("OpenFile");
        shown
            .field("at", &self.at)
            .field("media_type", &self.media_type)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}
