//! The updater of the app, for the `updates` area (PLAT-48): see [crate::updates].

use sw_updates_api::{UpdatesError, UpdatesStatusOwned};
use wire_weaver::call::CallError;

/// What an update command answers.
pub type UpdatesReply<T> = Result<T, CallError<UpdatesError>>;

/// What the app gives the `updates` area: its updater, behind vhrd_egui's `ve_self_update`.
///
/// Each call returns at once: a check and a download run in the background, and [Updater::status] shows them.
pub trait Updater: Send + Sync {
    /// What runs, what is installed and what the update check saw.
    fn status(&self) -> UpdatesStatusOwned;

    /// Starts a check for the newest release.
    ///
    /// # Errors
    ///
    /// When a check cannot run now, saying why.
    fn check(&self) -> UpdatesReply<()>;

    /// Starts the download of the newest release, or goes on with a paused or broken one.
    ///
    /// # Errors
    ///
    /// `NothingToDownload` when no release waits for it, or why none may be downloaded.
    fn download(&self) -> UpdatesReply<()>;

    /// Pauses the download that runs.
    ///
    /// # Errors
    ///
    /// `NothingToPause` when none runs.
    fn pause(&self) -> UpdatesReply<()>;

    /// Goes on with the paused download.
    ///
    /// # Errors
    ///
    /// `NothingPaused` when none is paused.
    fn resume(&self) -> UpdatesReply<()>;

    /// Installs the kept release `release` in place of the installed one.
    ///
    /// # Errors
    ///
    /// `UnknownRelease`, or why that release cannot be switched to.
    fn switch(&self, release: &str) -> UpdatesReply<()>;

    /// Ends the hold of an older release a switch chose.
    ///
    /// # Errors
    ///
    /// `NothingHeld` when none is held.
    fn follow(&self) -> UpdatesReply<()>;

    /// Closes the app and starts the installed release.
    ///
    /// # Errors
    ///
    /// `NothingNewer` when the installed release runs, or why the app cannot restart.
    fn restart(&self) -> UpdatesReply<()>;
}
