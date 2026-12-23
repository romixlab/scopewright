//! What a kind of device needs for an update, and the releases it can take.

use wire_weaver::call::{BoxFuture, Source};
use ww_firmware_info::VersionOwned;
use ww_si::{Bytes, Secs};

use crate::Cause;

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

/// The part of an update that differs between kinds of devices.
///
/// [update](crate::update) calls the steps in the order they stand here and asks the device for the restart itself.
/// Its future is dropped when the panel that started it closes. A write that began then has to go on to its end by
/// itself, or leave the device in its bootloader, where the next update finds it.
pub trait FirmwareUpdater: Send + Sync {
    /// The latest release.
    fn latest(&self) -> BoxFuture<'_, Result<Release, Source>>;

    /// Looks at the connection to the device of `role`, the image of `release` and its sum; answers the image's size.
    /// It changes nothing.
    fn check<'a>(&'a self, role: &'a str, release: &'a Release) -> BoxFuture<'a, Result<Bytes<u32>, Cause>>;

    /// Waits until the device of `role`, which was asked to restart, is in its bootloader.
    fn restarted<'a>(&'a self, role: &'a str) -> BoxFuture<'a, Result<(), Cause>>;

    /// Writes the image of `release` and tells `written` how much is in the flash.
    fn write<'a>(
        &'a self,
        role: &'a str,
        release: &'a Release,
        written: &'a (dyn Fn(Bytes<u32>) + Send + Sync),
    ) -> BoxFuture<'a, Result<(), Cause>>;

    /// Waits until the device of `role` answers again; answers the version the device tells.
    fn back<'a>(&'a self, role: &'a str) -> BoxFuture<'a, Result<VersionOwned, Cause>>;
}

/// The updater a crate has, submitted with `inventory::submit!`.
pub struct Linked(pub &'static dyn FirmwareUpdater);

inventory::collect!(Linked);

/// The updater the app links; `None` when it links none.
pub fn linked() -> Option<&'static dyn FirmwareUpdater> {
    inventory::iter::<Linked>.into_iter().map(|linked| linked.0).next()
}

impl Release {
    /// Whether it is newer than `running`. A release is newer than its own previews.
    pub fn is_newer_than(&self, running: &VersionOwned) -> bool {
        let rank = |version: &VersionOwned| (version.major, version.minor, version.patch, version.pre.is_none());
        rank(&self.version) > rank(running)
    }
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
}
