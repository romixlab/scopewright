//! What a guest may call at the other end of a link (SHR-1): say its name, list the files of the shared project, read
//! ranges of them, and tell and learn who looks where (SHR-3).
//!
//! The connection has proven the link's secret before any of these is reached. All but [ShareGuestApi::knock] are refused
//! until the owner says yes, and again once the owner ends the guest or the link.
//!
//! It is served to guests in place of the command API: a command that is not in it cannot be reached.
#![cfg_attr(not(feature = "std"), no_std)]

use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Millis, Nanos};

/// The protocol name (ALPN) of this API over iroh.
pub const PROTOCOL: &[u8] = b"scopewright-share/1";
/// Longest name a guest gives itself, in bytes; how many characters are taken is a setting of the owner's PC.
pub const NAME_MAX: usize = 256;
/// Longest title of a shared project, in bytes.
pub const TITLE_MAX: usize = 128;
/// Longest name of a shared file, in bytes.
pub const FILE_NAME_MAX: usize = 512;
/// Most files one answer lists; a project with more is not shared.
pub const FILES_MAX: usize = 16_384;
/// Most ranges a request can carry at all; the owner's PC takes fewer, 1,024 unless set.
pub const RANGES_WIRE_MAX: usize = 16_384;
/// The longest message a guest sends: a request of [RANGES_WIRE_MAX] ranges and a file name.
pub const REQUEST_LEN_MAX: Bytes<u32> = Bytes::new(256 << 10);
/// The least an owner may set as the bytes of one answer.
pub const READ_LEN_MIN: Bytes<u32> = Bytes::new(64 << 10);
/// The longest answer a guest's app takes, whatever the owner's PC would send.
pub const ANSWER_LEN_MAX: Bytes<u32> = Bytes::new(8 << 20);
/// Most lanes a selection names.
pub const LANES_MAX: usize = 32;
/// Most people one answer lists: the owner and as many guests as a link ever takes.
pub const PEOPLE_MAX: usize = 65;
/// The shortest time between two looks a guest tells, and between two answers about the others it takes.
pub const LOOK_GAP_MIN: Millis<u32> = Millis::new(50);

/// The API of a shared project, for the guests of its link.
#[ww_api_root]
pub trait ShareGuestApi {
    /// Asks the owner to let this guest look, under `name`. It answers once the owner says yes, or [Knock::Waits] after
    /// some seconds: ask again then. A guest the owner refuses is disconnected.
    #[effect(read)]
    fn knock(name: MaxLen<&'i str, NAME_MAX>) -> Result<Knock<'i>, GuestError>;

    /// The files of the project once they differ from what `seen` names, or no file after `wait` at most.
    #[effect(read)]
    fn files(seen: Seen, wait: Millis<u32>) -> Result<FilesNow<'i>, GuestError>;

    /// The bytes `ranges` of the file `name` in `generation`, one after the other.
    #[effect(read)]
    fn read(
        name: MaxLen<&'i str, FILE_NAME_MAX>,
        generation: Generation,
        ranges: MaxLen<RefVec<'i, ByteRange>, RANGES_WIRE_MAX>,
    ) -> Result<FileBytes<'i>, GuestError>;

    /// Tells where this guest looks now, in place of what it told before. Only the newest counts. Those that
    /// come faster than one in [LOOK_GAP_MIN] are refused as `Busy`.
    #[effect(read)]
    fn look(look: Look<'i>) -> Result<(), GuestError>;

    /// Where the owner looks, and the other guests where the owner lets them see each other: once it differs from `seen`,
    /// or after `wait` at most.
    #[effect(read)]
    fn people(seen: PeopleMark, wait: Millis<u32>) -> Result<PeopleNow<'i>, GuestError>;
}

/// The owner's answer so far.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum Knock<'i> {
    /// The owner did not answer yet.
    Waits,
    /// The owner said yes.
    Welcome {
        /// The name of the project.
        title: MaxLen<&'i str, TITLE_MAX>,
        /// What one read may ask for.
        limits: ReadLimits,
    },
}

/// The most one call of [ShareGuestApi::read] may ask for, as the owner set it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ReadLimits {
    /// Most ranges.
    pub ranges_max: Count<Item, u32>,
    /// Most bytes of all its ranges together, at least [READ_LEN_MIN].
    pub len_max: Bytes<u32>,
}

/// How far a guest knows the list of files. All zeros knows nothing.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Default))]
pub struct Seen {
    /// Which list: another one after the owner's app started again.
    pub list: u64,
    /// The last change in it.
    pub mark: u64,
}

/// Which bytes a name stands for: another one once the file is replaced.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Generation(pub [u8; 16]);

/// A range of a file.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ByteRange {
    /// Where it starts.
    pub offset: Bytes<u64>,
    /// How long it is.
    pub len: Bytes<u32>,
}

/// The files that changed.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FilesNow<'i> {
    /// What the guest knows with this answer.
    pub seen: Seen,
    /// These are all the files; else only those that changed.
    pub whole: bool,
    /// The files.
    pub files: MaxLen<RefVec<'i, SharedFile<'i>>, FILES_MAX>,
}

/// A file of the shared project.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SharedFile<'i> {
    /// Its name among the project's files, parted by `/`; never a path of the owner's PC.
    pub name: MaxLen<&'i str, FILE_NAME_MAX>,
    /// Which bytes the name stands for.
    pub generation: Generation,
    /// Up to where the file is final: those bytes never change in this generation.
    pub end: Bytes<u64>,
    /// It grows no more.
    pub closed: bool,
}

/// The bytes of a read.
#[derive_shrink_wrap(owned(feature = "std"), derive(Clone, PartialEq, Eq))]
pub struct FileBytes<'i> {
    /// The ranges asked for, one after the other.
    pub bytes: RefVec<'i, u8>,
}

impl core::fmt::Debug for FileBytes<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("FileBytes(..)")
    }
}

#[cfg(feature = "std")]
impl core::fmt::Debug for FileBytesOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FileBytes").field("len", &self.bytes.len()).finish()
    }
}

/// A part of the time. Times of a look are nanoseconds since 1970, as each PC's session has a zero of its own.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Stretch {
    /// Where it starts.
    pub start: Nanos<i64>,
    /// Where it ends, never before its start.
    pub end: Nanos<i64>,
}

/// A track of the shared project, by its number there.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Lane(pub u64);

/// Where a pointer is on the timeline.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Pointed {
    /// The time under it, in nanoseconds since 1970.
    pub at: Nanos<i64>,
    /// The lane it is over.
    pub lane: Option<Lane>,
}

/// A selection on the timeline.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Picked<'i> {
    /// The time it covers.
    pub span: Stretch,
    /// The lanes it covers; empty where it covers all.
    pub lanes: MaxLen<RefVec<'i, Lane>, LANES_MAX>,
}

/// Where somebody looks.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Look<'i> {
    /// The pointer, while it is over the timeline.
    pub pointer: Option<Pointed>,
    /// What is selected.
    pub picked: Option<Picked<'i>>,
    /// The time the window shows, for those who follow; `None` while this one follows somebody.
    pub shown: Option<Stretch>,
}

/// How far a guest knows where the others look. Zero knows nothing.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Default))]
pub struct PeopleMark(pub u64);

/// Who looks at the project besides the guest who asks.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PeopleNow<'i> {
    /// What the guest knows with this answer.
    pub mark: PeopleMark,
    /// All of them.
    pub people: MaxLen<RefVec<'i, Person<'i>>, PEOPLE_MAX>,
}

/// Somebody who looks at the project.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Person<'i> {
    /// Its number on the link; 0 is the owner.
    pub id: u32,
    /// What it calls itself. Nothing proves it.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// How long ago it last told where it looks.
    pub still: Millis<u32>,
    /// Where it looks.
    pub look: Look<'i>,
}

/// Why a guest's call was refused.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum GuestError {
    /// The owner did not let this guest in, or does no longer.
    NotLetIn,
    /// The name is empty, too long or holds characters that do not show.
    BadName,
    /// As many wait for the owner's yes, or run at once, as the owner's PC allows: ask again later.
    Busy,
    /// There is no such file.
    NoSuchFile,
    /// The file was replaced: ask for the list again.
    OldGeneration,
    /// The request has more ranges, or asks for more bytes, than the owner's PC gives at once.
    TooMuch,
    /// A range is empty or goes past the final end of the file.
    OutOfRange,
    /// The owner's PC cannot read the file now.
    Unreadable,
    /// A time of the look ends before it starts.
    BadLook,
}
ww_api::api_error!(GuestError);

/// `ShareGuest`, the API as an async trait that `sw_share` serves.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::ShareGuestApi, local_trait = "ShareGuest");
}
#[cfg(feature = "local")]
pub use local::ShareGuest;
