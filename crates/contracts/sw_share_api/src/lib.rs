//! Share commands: a link to a saved project started, answered and ended, and the link of another PC opened (SHR-1).
//!
//! [ShareApi] is the `share` area of the command API root (`sw_api`). Every command of it belongs to the person:
//! `sw_commands` refuses it to an agent or a script whatever the policy says. A guest at the other end of a link never
//! gets the command API, but the small one of `sw_share_guest_api`.
#![cfg_attr(not(feature = "std"), no_std)]

use sw_api_types::SessionId;
use ww_api::prelude::*;
use ww_si::{Bytes, Secs};

/// What every link to a shared project starts with. What stands after `#` never reaches a web server.
pub const LINK_PREFIX: &str = "https://scopewright.vhrd.tech/s#";
/// Longest text of a link, in bytes.
pub const LINK_MAX: usize = 1024;
/// Longest name a guest gives itself, in bytes; how many characters are taken is a setting of the PC that shares.
pub const NAME_MAX: usize = 256;
/// Longest title of a shared project, in bytes.
pub const TITLE_MAX: usize = 128;
/// Longest short form of a guest's key, in bytes.
pub const KEY_SHORT_MAX: usize = 8;
/// Longest reason or address of a relay, in bytes.
pub const TEXT_MAX: usize = 512;
/// Most links listed: those that live and those that ended a short while ago.
pub const SHARES_MAX: usize = 32;
/// Most guests listed of one link.
pub const GUESTS_MAX: usize = 256;
/// Most links of others listed.
pub const JOINS_MAX: usize = 16;

/// Whether `text` has the start of a link to a shared project; `join` tells whether it is one.
#[must_use]
pub fn is_link(text: &str) -> bool {
    text.trim_start().starts_with(LINK_PREFIX)
}

/// Commands that share a project by a link and open the link of another PC.
#[ww_trait(local = "Share")]
pub trait ShareApi {
    /// The links of this PC with their guests, and the links of other PCs opened here. No text of a link is in it.
    #[effect(read)]
    fn list() -> Result<ShareState<'i>, ShareError>;

    /// Makes a link to the saved project of the caller's session. Whoever has the link may ask to look, and sees the
    /// whole project file once the person says yes with `answer`.
    ///
    /// The link ends after `life`. Unless it is `kept`, it also ends when the project is closed or the app exits.
    #[effect(outbound, persist)]
    fn start(life: LinkLife, kept: bool) -> Result<ShareId, ShareError>;

    /// The text of the live link `share`, to give to somebody. It holds the link's secret.
    #[effect(read)]
    fn link(share: ShareId) -> Result<LinkText<'i>, ShareError>;

    /// Says yes or no to a guest who asks. A guest let in may come back until the link ends; one refused may not.
    #[effect(outbound)]
    fn answer(share: ShareId, guest: GuestId, yes: bool) -> Result<(), ShareError>;

    /// Ends one guest at once. That guest cannot come back with the same app.
    #[effect(outbound)]
    fn end_guest(share: ShareId, guest: GuestId) -> Result<(), ShareError>;

    /// Lets the guests of `share` see each other's names, pointers and selections (`on`, as every link starts), or only the
    /// owner's.
    #[effect(outbound, persist)]
    fn set_together(share: ShareId, on: bool) -> Result<(), ShareError>;

    /// Ends a link and all its guests at once. An ended link never lives again.
    #[effect(outbound, persist)]
    fn end(share: ShareId) -> Result<(), ShareError>;

    /// Ends every link of this PC at once.
    #[effect(outbound, persist)]
    fn end_all() -> Result<(), ShareError>;

    /// Asks the PC that made `link` to let this one look, under `name`. `list` shows how it goes.
    #[effect(outbound)]
    fn join(link: LinkText<'i>, name: MaxLen<&'i str, NAME_MAX>) -> Result<JoinId, ShareError>;

    /// Shows the project of a link whose owner said yes, in a session of its own that changes nothing.
    #[effect(outbound)]
    fn show(join: JoinId) -> Result<SessionId, ShareError>;

    /// Leaves the link of another PC and removes what was read of its project from this one.
    #[effect(outbound)]
    fn leave(join: JoinId) -> Result<(), ShareError>;
}

/// A link of this PC, numbered by the process.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct ShareId(pub u32);

/// A guest of a link, numbered by the link.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct GuestId(pub u32);

/// A link of another PC opened here, numbered by the process.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct JoinId(pub u32);

/// The text of a link. It holds the secret that opens the project, so it prints blanked.
#[derive_shrink_wrap(owned(feature = "std"), derive(Clone, PartialEq, Eq))]
pub struct LinkText<'i>(pub MaxLen<&'i str, LINK_MAX>);

impl core::fmt::Debug for LinkText<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("LinkText(blanked)")
    }
}

#[cfg(feature = "std")]
impl core::fmt::Debug for LinkTextOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("LinkText(blanked)")
    }
}

/// How long a link lives.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum LinkLife {
    /// Until this much time has passed.
    For {
        /// The time from the start.
        time: Secs<u32>,
    },
    /// Until the person ends it.
    UntilEnded,
}

/// The links of this PC and those of others opened here.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ShareState<'i> {
    /// The links of this PC, the newest last.
    pub shares: MaxLen<RefVec<'i, ShareView<'i>>, SHARES_MAX>,
    /// The links of other PCs opened here, the newest last.
    pub joins: MaxLen<RefVec<'i, JoinView<'i>>, JOINS_MAX>,
    /// Why this app shares nothing, such as the web build; `None` where it can.
    pub unavailable: Option<MaxLen<&'i str, TEXT_MAX>>,
}

/// A link of this PC.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ShareView<'i> {
    /// Its number.
    pub id: ShareId,
    /// The name of the project it shows.
    pub title: MaxLen<&'i str, TITLE_MAX>,
    /// The session of the project; `None` for a link kept from an earlier run of the app.
    pub session: Option<SessionId>,
    /// Whether it goes on when the project is closed and when the app starts again.
    pub kept: bool,
    /// Whether its guests see each other, and not the owner alone.
    pub together: bool,
    /// How it stands.
    pub phase: SharePhase,
    /// The time left; `None` for one that lives until it is ended.
    pub left: Option<Secs<u32>>,
    /// The relay the two ends meet at; `None` when they meet without one.
    pub relay: Option<MaxLen<&'i str, TEXT_MAX>>,
    /// Those who ask, those who look, and those let in who are away.
    pub guests: MaxLen<RefVec<'i, GuestView<'i>>, GUESTS_MAX>,
    /// What all its guests were sent.
    pub sent: Bytes<u64>,
    /// How many were turned away for want of a free place since the start.
    pub turned_away: u32,
    /// What keeps guests from reading, such as a file that is gone.
    pub trouble: Option<MaxLen<&'i str, TEXT_MAX>>,
}

/// How a link of this PC stands.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum SharePhase {
    /// Guests can come.
    Live,
    /// The person ended it, or its project was closed.
    Ended,
    /// Its time ran out.
    Expired,
}

/// A guest of a link.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct GuestView<'i> {
    /// Its number, as `answer` and `end_guest` take it.
    pub id: GuestId,
    /// What the guest calls itself. Nothing proves it.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// The first characters of the key its app made for this link.
    pub key: MaxLen<&'i str, KEY_SHORT_MAX>,
    /// Whether it asks, looks or is away.
    pub presence: GuestPresence,
    /// How it is connected.
    pub way: GuestWay,
    /// How long ago it asked.
    pub since: Secs<u32>,
    /// What it was sent.
    pub sent: Bytes<u64>,
}

/// Whether a guest asks, looks or is away.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum GuestPresence {
    /// It waits for the person's yes.
    Asks,
    /// It is let in and connected.
    Looks,
    /// It is let in and not connected.
    Away,
}

/// How a guest is connected.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum GuestWay {
    /// Not told, such as for a guest that is away.
    NotKnown,
    /// From PC to PC: each learns the other's IP address.
    Direct,
    /// Through the relay.
    Relay,
}

/// A link of another PC opened here.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct JoinView<'i> {
    /// Its number.
    pub id: JoinId,
    /// The name of the project, as the other PC calls it; empty before its owner's yes.
    pub title: MaxLen<&'i str, TITLE_MAX>,
    /// How it stands.
    pub state: JoinState<'i>,
    /// The session that shows it.
    pub session: Option<SessionId>,
}

/// How a link of another PC stands.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum JoinState<'i> {
    /// The other PC is being reached.
    Connecting,
    /// The owner is asked.
    WaitsForYes,
    /// The owner said yes and the project's files are looked up.
    Opening,
    /// `show` opens it.
    Ready,
    /// The other PC refused. It never tells why: the link may be wrong, ended or expired, or the owner said no.
    Refused,
    /// The owner let this PC in and ended it later.
    EndedByOwner,
    /// The other PC was not reached, or its answer cannot be used.
    Failed {
        /// Why.
        reason: MaxLen<&'i str, TEXT_MAX>,
    },
}

/// Why a command of sharing was refused.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum ShareError {
    /// The project is not saved to a file yet: save it first.
    NotSaved,
    /// The project is itself looked at over a link or written by another program: share it where it is open to write.
    NotYours,
    /// There is no such link, of this PC or of another one opened here.
    NoSuchLink,
    /// The link has ended.
    Ended,
    /// There is no such guest on the link.
    NoSuchGuest,
    /// The guest does not ask any more.
    NotAsking,
    /// As many guests look as the settings allow.
    GuestsFull,
    /// As many links are open as this app holds at once.
    SharesFull,
    /// The text is no link to a shared project, or one of a newer version.
    NotALink,
    /// The name is empty, too long or holds characters that do not show.
    BadName,
    /// The link of the other PC is not ready to show.
    NotReady,
    /// The life of a link is longer than a clock counts, or zero.
    BadLife,
}
ww_api::api_error!(ShareError);

/// `Share`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::ShareApi, local_trait = "Share");
}
#[cfg(feature = "local")]
pub use local::{Share, ShareDyn};
