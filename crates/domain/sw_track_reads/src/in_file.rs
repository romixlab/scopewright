//! The names that a track of a file is found by, which has no device (FILE-31).

use sw_api_types::{ROLE_MAX, RoleOwned, SourceRefOwned};
use sw_capture::{FILE_ROLE, path_in_file};
use sw_items::tape::FILE_DIMENSION;
use ww_api::prelude::MaxLen;

/// Letters of the digest that tells two names apart which would read the same, with the sign before it.
const DIGEST_LETTERS: usize = 9;

/// The source that a track of a file is, by each of its names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InFile {
    /// As `session.sources.list` names it: the role `file`, and the label with the file behind it, `arm.shoulder[arm_log.mcap]`.
    pub source: SourceRefOwned,
    /// As a person may write it, and as the pose sets made by earlier versions have it: the name of the file without its ending
    /// as the role, and the label.
    short: SourceRefOwned,
}

impl InFile {
    /// The track `label` of a file. `dimension` gives a dimension of the track; `None` for a track of no file, and for a label
    /// longer than a source holds.
    #[must_use]
    pub fn of<'d>(dimension: impl Fn(&str) -> Option<&'d str>, label: &str) -> Option<Self> {
        let file = dimension(FILE_DIMENSION)?;
        let short = named(role_of(file), label.to_owned())?;
        // a label that leaves no room for the file has the short name alone
        let source = named(FILE_ROLE.to_owned(), path_in_file(label, file)).unwrap_or_else(|| short.clone());
        Some(Self { source, short })
    }

    /// Its names, each once.
    pub(crate) fn names(&self) -> impl Iterator<Item = &SourceRefOwned> {
        core::iter::once(&self.source).chain(Some(&self.short).filter(|short| **short != self.source))
    }

    /// Whether `path` under `role` names it.
    #[must_use]
    pub fn is_named(&self, role: &str, path: &str) -> bool {
        self.names().any(|name| name.role.0.as_str() == role && name.path.as_str() == path)
    }
}

fn named(role: String, path: String) -> Option<SourceRefOwned> {
    Some(SourceRefOwned {
        role: RoleOwned(MaxLen::new(role).ok()?),
        path: MaxLen::new(path).ok()?,
    })
}

/// The file name `file` as a role: letters and digits stay, anything else is a `-`. A name that is cut, or that has letters a role
/// has not, ends in a digest of it, so that no two files are taken for one.
fn role_of(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let stem = if stem.is_empty() { file } else { stem };
    let letter = |letter: char| {
        if letter.is_ascii_alphanumeric() || letter == '_' {
            letter
        } else {
            '-'
        }
    };
    let role: String = stem.chars().map(letter).collect();
    if !role.is_empty() && stem.is_ascii() && role.len() <= ROLE_MAX {
        return role;
    }
    let kept: String = role.chars().take(ROLE_MAX.saturating_sub(DIGEST_LETTERS)).collect();
    format!("{kept}-{:08x}", digest(stem))
}

/// The FNV-1a digest of `text`, the same in every build: a binding is kept with the project.
fn digest(text: &str) -> u32 {
    text.bytes()
        .fold(0x811c_9dc5, |digest: u32, byte| (digest ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::role_is_valid;

    fn role(file: &str) -> String {
        let source = in_file(file, "imu.x").expect("a track of a file").short;
        assert!(role_is_valid(source.role.0.as_str()), "{source:?}");
        assert_eq!(source.path.as_str(), "imu.x");
        source.role.0.as_str().to_owned()
    }

    fn in_file(file: &str, label: &str) -> Option<InFile> {
        InFile::of(|name| (name == FILE_DIMENSION).then_some(file), label)
    }

    #[test]
    fn a_track_has_the_name_of_the_list_and_the_short_one() {
        let track = in_file("arm_log.mcap", "arm.bus").expect("a track of a file");
        assert_eq!((track.source.role.0.as_str(), track.source.path.as_str()), ("file", "arm.bus[arm_log.mcap]"));
        assert!(track.is_named("file", "arm.bus[arm_log.mcap]"));
        assert!(track.is_named("arm_log", "arm.bus"));
        assert!(!track.is_named("file", "arm.bus"));
        assert!(!track.is_named("arm_log", "arm.bus[arm_log.mcap]"));
    }

    #[test]
    fn a_label_without_room_for_its_file_has_the_short_name() {
        let label = "x".repeat(128);
        let track = in_file("arm.mcap", &label).expect("the label fits alone");
        assert_eq!(track.source.role.0.as_str(), "arm");
        assert_eq!(track.names().count(), 1);
    }

    #[test]
    fn the_name_of_the_file_stands_for_the_device() {
        assert_eq!(role("arm_log.mcap"), "arm_log");
        assert_eq!(role("arm 2026-12-30.run.mcap"), "arm-2026-12-30-run");
        assert_eq!(InFile::of(|_| None, "imu.x"), None, "a track of no file");
        let long = "x".repeat(200);
        assert_eq!(InFile::of(|_| Some("arm.mcap"), &long), None, "a label no source holds");
    }

    #[test]
    fn two_files_never_read_as_one() {
        let long = |end: &str| role(&format!("{}{end}.mcap", "a-very-long-name-of-a-log-of-a-robot-"));
        assert_ne!(long("1"), long("2"));
        assert_ne!(role("рука.mcap"), role("нога.mcap"));
        let _valid = role(".mcap");
    }
}
