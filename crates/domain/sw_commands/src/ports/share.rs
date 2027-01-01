//! What shares projects by link (SHR-1): see [crate::share].

use crate::ports::onlookers::{Look, Onlooker};
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
use sw_api_types::SessionId;
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::eventfull_store::StoreFiles;
use sw_share_api::{GuestId, JoinId, LinkTextOwned, ShareId, ShareStateOwned};
use sw_share_api::{LinkLife, ShareError};
use wire_weaver::call::BoxFuture;
use wire_weaver::call::CallError;

/// What a command of sharing answers.
pub type ShareReply<T> = Result<T, CallError<ShareError>>;

/// A project to share by a new link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewShare {
    /// Its file on this PC; its folder of files lies beside it.
    pub file: PathBuf,
    /// The name guests see.
    pub title: String,
    /// The session that has it open.
    pub session: SessionId,
    /// How long the link lives.
    pub life: LinkLife,
    /// Whether it goes on when the project is closed and the app starts again.
    pub kept: bool,
}

/// The project of another PC, ready to open.
#[cfg(not(target_arch = "wasm32"))]
pub struct Shown {
    /// The files of the project, read from the other PC as they are asked for.
    pub files: Arc<dyn StoreFiles>,
    /// Where `files` show the project's own file. Nothing lies there on this PC.
    pub project: PathBuf,
    /// The name its owner gives it.
    pub title: String,
}

/// The web build opens no project of another PC.
#[cfg(target_arch = "wasm32")]
pub enum Shown {}

/// What the app gives the `share` area. Every call but [Sharer::start] returns at once.
pub trait Sharer: Send + Sync {
    /// The links of this PC and those of others opened here.
    fn list(&self) -> ShareStateOwned;

    /// Counts what changed in that list, but for the times and the bytes in it.
    fn revision(&self) -> u64;

    /// Makes a link to a project.
    fn start(&self, share: NewShare) -> BoxFuture<'static, ShareReply<ShareId>>;

    /// The text of a live link.
    ///
    /// # Errors
    ///
    /// `NoSuchLink` or `Ended`.
    fn link(&self, share: ShareId) -> ShareReply<LinkTextOwned>;

    /// Answers a guest who asks.
    ///
    /// # Errors
    ///
    /// Why nobody is let in or refused by it, such as `GuestsFull`.
    fn answer(&self, share: ShareId, guest: GuestId, yes: bool) -> ShareReply<()>;

    /// Ends a guest at once.
    ///
    /// # Errors
    ///
    /// `NoSuchLink` or `NoSuchGuest`.
    fn end_guest(&self, share: ShareId, guest: GuestId) -> ShareReply<()>;

    /// Lets the guests of a link see each other, or the owner alone.
    ///
    /// # Errors
    ///
    /// `NoSuchLink` or `Ended`, or the kept link could not be written.
    fn set_together(&self, share: ShareId, on: bool) -> ShareReply<()>;

    /// The window that shows `session` looks at it so, in place of what it told before. Nothing waits for it: the newest
    /// goes out as the links carry it.
    fn look(&self, session: SessionId, look: &Look);

    /// Those at the other ends of the links of `session`, and where they look.
    fn onlookers(&self, session: SessionId) -> Vec<Onlooker>;

    /// Ends a link at once.
    ///
    /// # Errors
    ///
    /// `NoSuchLink` or `Ended`.
    fn end(&self, share: ShareId) -> ShareReply<()>;

    /// Ends every link of this PC at once.
    fn end_all(&self);

    /// The project of `session` closed: ends its links, unless they are kept, and leaves the link it showed.
    fn closed(&self, session: SessionId);

    /// Asks the PC that made `link` to let this one look, under `name`.
    ///
    /// # Errors
    ///
    /// `NotALink`, `BadName` or `SharesFull`.
    fn join(&self, link: &LinkTextOwned, name: &str) -> ShareReply<JoinId>;

    /// The project of a link whose owner said yes.
    ///
    /// # Errors
    ///
    /// `NoSuchLink` or `NotReady`.
    fn shown(&self, join: JoinId) -> ShareReply<Shown>;

    /// `session` shows the project of `join`; whether the link is still there.
    fn opened(&self, join: JoinId, session: SessionId) -> bool;

    /// Leaves a link of another PC; the session that shows it.
    ///
    /// # Errors
    ///
    /// `NoSuchLink`.
    fn leave(&self, join: JoinId) -> ShareReply<Option<SessionId>>;
}
