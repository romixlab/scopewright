//! Where the data that has no place in time lies: a path in a project, on this PC or in a place attached to it (DATA-1).

use ww_api::prelude::*;

/// Longest path of an entry, in bytes, its root and every `/` counted.
pub const DATA_PATH_MAX: usize = 1024;
/// Longest name of a place attached from elsewhere, in bytes.
pub const DATA_PLACE_NAME_MAX: usize = 64;

/// The first part of an entry's path: what kind of value lies there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DataRoot {
    /// `files/`: a file with its bytes.
    Files,
    /// `data/`: a table or a grid.
    Data,
    /// `scripts/`: a script.
    Scripts,
    /// `settings/`: a setting of the project, its key as the settings files spell it.
    Settings,
}

impl DataRoot {
    /// Every root.
    pub const ALL: [Self; 4] = [Self::Files, Self::Data, Self::Scripts, Self::Settings];

    /// The root as a path begins, with its `/`: `files/`.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Files => "files/",
            Self::Data => "data/",
            Self::Scripts => "scripts/",
            Self::Settings => "settings/",
        }
    }

    /// The root of `path` and what follows it: `Data` and `sweeps/gain` of `data/sweeps/gain`. `None` for a path that is
    /// no entry's: another root, no name, an empty part, longer than [DATA_PATH_MAX].
    ///
    /// Paths are compared by their exact bytes. This says nothing of odd characters in a name: whoever writes a file to
    /// disk or takes a name in checks those.
    #[must_use]
    pub fn split(path: &str) -> Option<(Self, &str)> {
        if path.len() > DATA_PATH_MAX {
            return None;
        }
        let (root, rest) = Self::ALL.into_iter().find_map(|root| Some((root, path.strip_prefix(root.prefix())?)))?;
        rest.split('/').all(|part| !part.is_empty()).then_some((root, rest))
    }
}

/// The path of an entry in its place: `data/sweeps/efficiency`, `files/photos/setup.jpg`, `scripts/burn-in`,
/// `settings/timeline.fold_lanes`. A root, then folders and a name with `/` between; [DataRoot::split] checks a text.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct DataPath<'i>(pub MaxLen<&'i str, DATA_PATH_MAX>);

/// Where an entry is kept.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash), ww_repr = unib32)]
pub enum DataPlace<'i> {
    /// In the project of the caller's session.
    Project,
    /// On this PC, for every project.
    Pc,
    /// In a place attached from elsewhere, by its name: a folder on another drive, the data of another project. It is
    /// only read.
    Attached(MaxLen<&'i str, DATA_PLACE_NAME_MAX>),
}

/// One entry, wherever it is kept.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct DataRef<'i> {
    /// Where it is kept.
    pub place: DataPlace<'i>,
    /// Its path there.
    pub path: DataPath<'i>,
}

#[cfg(test)]
mod tests {
    use super::{DATA_PATH_MAX, DataRoot};

    #[test]
    fn a_path_is_a_root_then_folders_and_a_name() {
        assert_eq!(DataRoot::split("data/sweeps/gain"), Some((DataRoot::Data, "sweeps/gain")));
        assert_eq!(DataRoot::split("settings/timeline.fold_lanes"), Some((DataRoot::Settings, "timeline.fold_lanes")));
        for root in DataRoot::ALL {
            assert_eq!(DataRoot::split(&(root.prefix().to_owned() + "a")), Some((root, "a")));
        }
    }

    #[test]
    fn what_is_no_path_of_an_entry_is_told() {
        for path in [
            "",
            "data",
            "data/",
            "data//gain",
            "data/gain/",
            "/data/gain",
            "Data/gain",
            "layouts/gain",
            "gain",
        ] {
            assert_eq!(DataRoot::split(path), None, "{path:?}");
        }
    }

    #[test]
    fn a_path_has_1024_bytes_with_its_root() {
        let longest = format!("files/{}", "a".repeat(DATA_PATH_MAX - "files/".len()));
        assert!(DataRoot::split(&longest).is_some());
        assert!(DataRoot::split(&(longest + "a")).is_none());
    }
}
