//! A file any reader may take in: who takes it, and what it holds (DATA-15).

use eventfull_dataset::HeldTable;
use eventfull_module_api::{GroupValueOwned, SettingsGroupOwned};
use eventfull_reader_api::{FoundOwned, PartOwned, ReaderInfoOwned, Sure};
use sw_modules::{Kept, ReaderModule};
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
    /// What the file is to the project that keeps it as it is, by its first bytes.
    pub kept: Kept,
}

impl Offered {
    /// The same readers, to start with `wanted`, which the person chose before the file. Nothing changes where it says that the
    /// file is not its own, or where it has the network: the person is asked with the file in view then.
    #[must_use]
    pub fn preferring(mut self, wanted: &ReaderId) -> Self {
        let takes = |offer: &ReaderOffer| offer.id == *wanted && offer.sure != Sure::No && !offer.has_network;
        let at = self.readers.iter().position(takes).and_then(|at| u32::try_from(at).ok());
        self.best = at.map(Index::new).or(self.best);
        self
    }
}

/// How a file is to be read.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadAs {
    /// With this reader.
    pub reader: ReaderId,
    /// The values of its settings groups.
    pub settings: Vec<GroupValueOwned>,
}

impl ReadAs {
    /// With `reader`, as one of the modules `in_use` has it, and the settings that module starts with: nobody chose any.
    #[must_use]
    pub fn by_default(reader: ReaderId, in_use: &[ReaderModule]) -> Self {
        let module = in_use.iter().find(|module| module.id == reader.module);
        let groups = module.and_then(|module| {
            let offer = module.offers.iter().find(|offer| offer.id == reader.reader)?;
            Some((offer, &module.groups))
        });
        let value = |group: &SettingsGroupOwned| GroupValueOwned { group: group.id.clone(), value: group.initial.clone() };
        let settings = groups.map_or_else(Vec::new, |(offer, groups)| {
            let named = |id: &String| groups.iter().find(|group| group.id == *id).map(value);
            offer.settings.iter().filter_map(named).collect()
        });
        Self { reader, settings }
    }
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

#[cfg(test)]
mod tests {
    use super::{Kept, Offered, ReaderId, ReaderOffer};
    use eventfull_reader_api::{ReaderInfoOwned, Sure};
    use ww_si::Index;

    fn id(reader: &str) -> ReaderId {
        ReaderId { module: "org.example.lab".to_owned(), reader: reader.to_owned() }
    }

    fn offer(reader: &str, (sure, has_network): (Sure, bool)) -> ReaderOffer {
        ReaderOffer {
            id: id(reader),
            info: ReaderInfoOwned {
                id: reader.to_owned(),
                label: String::new(),
                about: String::new(),
                extensions: vec![],
                signatures: vec![],
                settings: vec![],
            },
            module_label: String::new(),
            is_program: true,
            has_network,
            groups: vec![],
            sure,
            reason: String::new(),
        }
    }

    #[test]
    fn the_reader_the_person_chose_is_the_best_unless_it_refuses_or_has_the_network() {
        let readers = vec![
            offer("sure", (Sure::Sure, false)),
            offer("perhaps", (Sure::Perhaps, false)),
            offer("online", (Sure::Perhaps, true)),
            offer("not", (Sure::No, false)),
        ];
        let offered = Offered { readers, best: Some(Index::new(0)), kept: Kept::Unknown };
        let best = |wanted: &str| offered.clone().preferring(&id(wanted)).best;
        assert_eq!(best("perhaps"), Some(Index::new(1)));
        for kept in ["sure", "online", "not", "gone"] {
            assert_eq!(best(kept), Some(Index::new(0)), "{kept}");
        }
    }
}
