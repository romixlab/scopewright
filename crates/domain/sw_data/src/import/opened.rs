//! A file any reader may take in: who takes it, and what it holds (DATA-15).

use eventfull_dataset::HeldTable;
use eventfull_module_api::{GroupValueOwned, SettingsGroupOwned};
use eventfull_reader_api::{FoundOwned, PartOwned, ReaderInfoOwned, Sure};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Index};

/// The most rows of each part a look at a file shows.
pub const FIRST_ROWS_MAX: Count<Item, u32> = Count::new(20);

/// Which reader, by its module.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReaderId {
    /// The id of the module.
    pub module: String,
    /// The id of the reader in it.
    pub reader: String,
}

/// A reader that may take a file.
#[derive(Debug, Clone)]
pub struct ReaderOffer {
    /// Which.
    pub id: ReaderId,
    /// What it says of itself.
    pub info: ReaderInfoOwned,
    /// The name of its module.
    pub module_label: String,
    /// Whether the module is a program the person allowed. Its texts come from outside then.
    pub is_program: bool,
    /// Whether the person gave that program the network: a file it reads may leave this PC. It was not asked then, so
    /// [sure](Self::sure) and [reason](Self::reason) are what the app sees by itself.
    pub has_network: bool,
    /// The settings groups it uses, in its order.
    pub groups: Vec<SettingsGroupOwned>,
    /// How sure it is that the file is its own.
    pub sure: Sure,
    /// Why, as a sentence.
    pub reason: String,
}

/// Who may take a file.
#[derive(Debug, Clone)]
pub struct Offered {
    /// The readers, the surest first: one that knows the first bytes stands before one that goes by the extension. Those
    /// that say why it is not theirs stand last.
    pub readers: Vec<ReaderOffer>,
    /// The one to start with. `None` where no reader takes it, or where the person has to choose: between several, or whether
    /// a program with the network may have the file.
    pub best: Option<Index<Item, u32>>,
}

/// How a file is to be read.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadAs {
    /// With this reader.
    pub reader: ReaderId,
    /// The values of its settings groups.
    pub settings: Vec<GroupValueOwned>,
}

/// Which version of a file: two of one file that differ have other bytes, or may have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersion {
    /// How many bytes it has.
    pub size: Bytes<u64>,
    /// What the one who has it knows it by: [FileBytes::mark](super::FileBytes::mark).
    pub mark: String,
}

/// What a file holds, before anything of it is taken in.
#[derive(Debug, Clone, PartialEq)]
pub struct Looked {
    /// The parts, the notes, and what would be left out, as the reader says it.
    pub found: FoundOwned,
    /// The first rows of each part, at most [FIRST_ROWS_MAX]; `None` for a grid.
    pub first: Vec<Option<HeldTable>>,
    /// The version of the file that was looked at.
    pub version: FileVersion,
}

impl Looked {
    /// What an import is held to, where this look read the file as `read_as` says.
    pub fn seen(&self, read_as: ReadAs) -> Seen {
        Seen {
            read_as,
            version: self.version.clone(),
            parts: self.found.parts.clone(),
        }
    }
}

/// What the person saw of a file when they chose what to take in. An import takes this in, and nothing else.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    /// How the file was read, and is read again.
    pub read_as: ReadAs,
    /// The version of the file.
    pub version: FileVersion,
    /// Its parts.
    pub parts: Vec<PartOwned>,
}
