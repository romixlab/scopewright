//! What updates a kind of device, and the releases it can take.

use wire_weaver::call::{BoxFuture, Source};
use ww_firmware_info::VersionOwned;
use ww_si::Secs;

use crate::{Cause, Flash, Run};

/// How many notes of a release are kept.
pub const NOTES_MAX: usize = 8;
/// How long a note of a release is, in bytes.
pub const NOTE_LEN_MAX: usize = 200;
/// How long the day of a release is as text, in bytes.
pub const PUBLISHED_LEN_MAX: usize = 32;

/// A released firmware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Its version.
    pub version: VersionOwned,
    /// The day it came out, as text: `9 Dec 2026`.
    pub published: String,
    /// What is new in it, a sentence each.
    pub notes: Vec<String>,
    /// How long an update to it takes, where that is known.
    pub takes: Option<Secs<u32>>,
}

/// What updates one kind of device, given to the session by the app.
///
/// It opens its own connection to a device, so the session closes its own first and opens it again only once
/// [Self::update] answered. Which image a device takes is decided here alone: an older, unsigned or foreign one is
/// refused, saying why.
pub trait FirmwareUpdater: Send + Sync {
    /// The latest release.
    fn latest(&self) -> BoxFuture<'_, Result<Release, Source>>;

    /// What is in the flash of the device of `serial` that waits in its bootloader since an update by this updater
    /// broke; `None` for every other device. [Self::update] finishes one that waits.
    fn waiting(&self, serial: &str) -> Option<Flash>;

    /// Takes the device of `serial` to `release`, told in `run`; answers the version the device tells afterwards. An
    /// update that began goes on to its end when the future is dropped.
    fn update<'a>(&'a self, serial: &'a str, release: &'a Release, run: Run) -> BoxFuture<'a, Result<VersionOwned, Cause>>;
}

impl Release {
    /// This release with its texts cut to their limits: they come from outside.
    #[must_use]
    pub fn clipped(mut self) -> Self {
        self.published.truncate(self.published.floor_char_boundary(PUBLISHED_LEN_MAX));
        self.notes.truncate(NOTES_MAX);
        for note in &mut self.notes {
            note.truncate(note.floor_char_boundary(NOTE_LEN_MAX));
        }
        self
    }

    /// Whether it is newer than `running`. A release is newer than its own previews.
    pub fn is_newer_than(&self, running: &VersionOwned) -> bool {
        rank(&self.version) > rank(running)
    }
}

/// One part of a preview's name, in the order of semantic versions: numbers by value, and before words.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PreviewPart<'a> {
    Number(u64),
    Word(&'a str),
}

/// What orders `version` among others: its numbers, a release after its previews, then the preview's parts.
fn rank(version: &VersionOwned) -> ([u32; 3], bool, Vec<PreviewPart<'_>>) {
    let numbers = [version.major, version.minor, version.patch].map(|part| part.0);
    let parts = version.pre.iter().flat_map(|pre| pre.split('.'));
    let parts = parts.map(|part| part.parse().map_or(PreviewPart::Word(part), PreviewPart::Number));
    (numbers, version.pre.is_none(), parts.collect())
}

/// The version `text` writes, `0.25.0-rc.1`: what [version_text] wrote; `None` for a text that is none.
pub fn read_version(text: &str) -> Option<VersionOwned> {
    let split = |text: &str, mark| match text.split_once(mark) {
        Some((before, after)) => (before.to_owned(), Some(after.to_owned())),
        None => (text.to_owned(), None),
    };
    let (rest, build) = split(text, '+');
    let (numbers, pre) = split(&rest, '-');
    let numbers: Vec<u32> = numbers.split('.').map(|number| number.parse().ok()).collect::<Option<_>>()?;
    let [major, minor, patch] = numbers[..] else { return None };
    Some(VersionOwned { pre, build, ..VersionOwned::new(major, minor, patch) })
}

/// `version` as people write it: `0.25.0-rc.1`.
pub fn version_text(version: &VersionOwned) -> String {
    let mut text = [version.major, version.minor, version.patch].map(|part| part.0.to_string()).join(".");
    for (mark, part) in [('-', &version.pre), ('+', &version.build)] {
        if let Some(part) = part {
            text.push(mark);
            text.push_str(part);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(version: VersionOwned) -> Release {
        Release {
            version,
            published: String::new(),
            notes: Vec::new(),
            takes: None,
        }
    }

    #[test]
    fn a_release_is_newer_by_number_not_by_text() {
        let latest = release(VersionOwned::new(0, 10, 0));
        assert!(latest.is_newer_than(&VersionOwned::new(0, 9, 9)));
        assert!(!latest.is_newer_than(&VersionOwned::new(0, 10, 0)));
        assert!(!latest.is_newer_than(&VersionOwned::new(1, 0, 0)));
    }

    #[test]
    fn a_release_is_newer_than_its_preview() {
        let preview = VersionOwned { pre: Some("rc.1".to_owned()), ..VersionOwned::new(0, 10, 0) };
        assert!(release(VersionOwned::new(0, 10, 0)).is_newer_than(&preview));
        assert!(!release(preview.clone()).is_newer_than(&VersionOwned::new(0, 10, 0)));
        assert_eq!(version_text(&preview), "0.10.0-rc.1");
    }

    #[test]
    fn long_texts_are_cut_at_a_character() {
        let long = Release {
            published: "é".repeat(PUBLISHED_LEN_MAX),
            notes: vec![format!("a{}", "é".repeat(NOTE_LEN_MAX)); NOTES_MAX + 1],
            ..release(VersionOwned::new(0, 10, 0))
        };
        let cut = long.clipped();
        assert_eq!(cut.published.len(), PUBLISHED_LEN_MAX);
        assert_eq!(cut.notes.len(), NOTES_MAX);
        assert!(cut.notes.iter().all(|note| note.len() == NOTE_LEN_MAX - 1));
    }

    #[test]
    fn previews_come_in_their_order() {
        let preview = |pre: &str| VersionOwned { pre: Some(pre.to_owned()), ..VersionOwned::new(0, 10, 0) };
        for (older, newer) in [("rc.1", "rc.2"), ("rc.9", "rc.10"), ("beta.3", "rc.1"), ("rc", "rc.1"), ("1", "rc")] {
            assert!(release(preview(newer)).is_newer_than(&preview(older)), "{newer} after {older}");
            assert!(!release(preview(older)).is_newer_than(&preview(newer)), "{older} before {newer}");
        }
    }
}
