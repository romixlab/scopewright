//! The files a browser page has of the person (PLAT-6): see [crate::page_files].

use std::sync::Arc;
use sw_api_types::SessionId;
use wire_weaver::call::BoxFuture;

/// The files a person gave a page, and those the page gives back.
pub trait PageFiles: Send + Sync {
    /// The bytes of the file the person picked under `name`, which the page then lets go of; `None` for a name they
    /// did not pick.
    fn take(&self, name: &str) -> Option<Arc<[u8]>>;

    /// Gives the person `bytes` as the file `name`, a download.
    ///
    /// # Errors
    ///
    /// Why the page refused, in words.
    fn give(&self, name: &str, bytes: Vec<u8>) -> Result<(), String>;

    /// Whether the page can write to `file`.
    fn writes(&self, file: PageFile<'_>) -> bool;

    /// Asks the browser whether the page may write to `file` now. With `ask` the browser may put the question to the
    /// person, else it is refused what it was not allowed before.
    ///
    /// # Errors
    ///
    /// Why it may not, in words.
    fn allow(&self, file: PageFile<'_>, ask: bool) -> BoxFuture<'static, Result<(), String>>;

    /// Writes `bytes` as all of `file`, which keeps what it held when that fails.
    ///
    /// # Errors
    ///
    /// Why it is not written, in words.
    fn write(&self, file: PageFile<'_>, bytes: Vec<u8>) -> BoxFuture<'static, Result<(), String>>;

    /// The session that has the file chosen as `name` already: the same file, not one of the same name elsewhere.
    fn holder(&self, name: &str) -> Option<SessionId>;

    /// Keeps the file chosen as `name` as the one of `session`, in place of the one it had.
    fn keep(&self, session: SessionId, name: &str);

    /// Lets go of the file of `session`, if it has one.
    fn forget(&self, session: SessionId);
}

/// A file a page may write to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageFile<'a> {
    /// The one the person chose last, by this name: in the save dialog, or the one [PageFiles::take] gave.
    Chosen(&'a str),
    /// The one kept for a session.
    Kept(SessionId),
}
