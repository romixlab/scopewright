//! Update commands: the running and kept releases, the update check, download, switch and restart (PLAT-48).
//!
//! [UpdatesApi] is the `updates` area of the command API root (`sw_api`). The app does the work with vhrd_egui's
//! `ve_self_update`: a check runs in the background and [UpdatesApi::status] shows how it went. A build that does not
//! update itself, such as a distro package, a dev build or the web build, refuses a check, saying why.
#![cfg_attr(not(feature = "std"), no_std)]

use ww_api::prelude::*;
use ww_si::Bytes;

/// Most kept releases listed.
pub const RELEASES_MAX: usize = 32;
/// Longest release id, in bytes: the name of its folder, "0.28.0-ef34aa12".
pub const RELEASE_ID_MAX: usize = 128;
/// Longest version, in bytes: "0.28.0-beta.2".
pub const VERSION_MAX: usize = 64;
/// Longest label of what runs, in bytes: "0.28.0 (ef34aa1, 2 Dec 2026)".
pub const LABEL_MAX: usize = 160;
/// Longest note or reason, in bytes.
pub const TEXT_MAX: usize = 512;

/// Commands that show and change which release of the app runs.
#[ww_trait(local = "Updates")]
pub trait UpdatesApi {
    /// What runs, which release is installed, the kept releases and the update check's state.
    #[effect(read)]
    fn status() -> Result<UpdatesStatus<'i>, UpdatesError>;

    /// Asks for the newest release of the channel now, in the background; `status` shows what it found. Refused
    /// while updates are off, in a build that does not update itself, and while a check or download runs.
    #[effect(outbound)]
    fn check() -> Result<(), UpdatesError>;

    /// Downloads the release a check found and checks its signature, in the background; once it is installed,
    /// `restart` runs it.
    #[effect(outbound, persist)]
    fn download() -> Result<(), UpdatesError>;

    /// Installs the kept release `release` again in place of the installed one; `restart` then runs it.
    #[effect(persist)]
    fn switch(release: MaxLen<&'i str, RELEASE_ID_MAX>) -> Result<(), UpdatesError>;

    /// Closes the app and starts the installed release with the same arguments. While a capture records it is
    /// refused with `Recording`, unless `anyway`: the restart then stops the capture.
    #[effect(destructive)]
    fn restart(anyway: bool) -> Result<(), UpdatesError>;
}

/// What runs, what is installed and what the update check saw.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct UpdatesStatus<'i> {
    /// What runs: a kept release's version and commit, or the build's version where it was not installed.
    pub running: MaxLen<&'i str, LABEL_MAX>,
    /// The id of the installed release, which the next start runs; `None` where the build was not installed.
    pub installed: Option<MaxLen<&'i str, RELEASE_ID_MAX>>,
    /// Whether the installed release is another than the one that runs: `restart` then runs it.
    pub restart_offered: bool,
    /// The kept releases, newest first, at most [RELEASES_MAX].
    pub releases: MaxLen<RefVec<'i, KeptRelease<'i>>, RELEASES_MAX>,
    /// What the update check does now.
    pub state: CheckState<'i>,
    /// Why a check cannot run, such as updates being off; `None` when `check` may be called.
    pub check_refused: Option<MaxLen<&'i str, TEXT_MAX>>,
    /// The newest version a check saw.
    pub newest_seen: Option<MaxLen<&'i str, VERSION_MAX>>,
}

/// A release kept on disk.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeptRelease<'i> {
    /// Its id, the name of its folder, as `switch` takes it.
    pub id: MaxLen<&'i str, RELEASE_ID_MAX>,
    /// Its version.
    pub version: MaxLen<&'i str, VERSION_MAX>,
    /// Whether it runs now.
    pub runs: bool,
    /// Whether it is installed: the next start runs it.
    pub installed: bool,
    /// What happened to it here: "on trial", "proved itself here", "failed its trial here".
    pub note: Option<MaxLen<&'i str, TEXT_MAX>>,
    /// Why `switch` refuses it; `None` when it may be switched to.
    pub switch_refused: Option<MaxLen<&'i str, TEXT_MAX>>,
}

/// What the update check does.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum CheckState<'i> {
    /// Nothing runs.
    Idle,
    /// A check runs.
    Checking,
    /// The last check found nothing newer.
    UpToDate,
    /// A newer release waits for its download.
    Available {
        /// Its version.
        version: MaxLen<&'i str, VERSION_MAX>,
        /// The size of its download.
        size: Bytes<u64>,
    },
    /// A newer release downloads.
    Downloading {
        /// Its version.
        version: MaxLen<&'i str, VERSION_MAX>,
        /// How much arrived.
        done: Bytes<u64>,
        /// The size of the download.
        total: Bytes<u64>,
    },
    /// A downloaded release's signature and contents are checked.
    Verifying {
        /// Its version.
        version: MaxLen<&'i str, VERSION_MAX>,
    },
    /// The last check or download failed; what runs and what is installed stayed as they were.
    Failed {
        /// Why.
        reason: MaxLen<&'i str, TEXT_MAX>,
    },
}

/// Why an update command was refused.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum UpdatesError {
    /// A capture records: restart with `anyway` to stop it.
    Recording,
    /// No kept release has that id.
    UnknownRelease,
    /// The installed release runs already: a restart would start the same one.
    NothingNewer,
    /// No release waits for its download.
    NothingToDownload,
}
ww_api::api_error!(UpdatesError);

/// `Updates`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::UpdatesApi, local_trait = "Updates");
}
#[cfg(feature = "local")]
pub use local::{Updates, UpdatesDyn};
