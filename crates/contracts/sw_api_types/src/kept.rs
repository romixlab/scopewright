//! Grants kept on this PC: a person's "always" to an agent's question, which holds in every project and after a restart.

use ww_api::prelude::*;
use ww_self::Effects;

use crate::actors::GrantId;
use crate::ids::{DeviceKey, Role};
#[cfg(feature = "std")]
use crate::ids::{DeviceKeyOwned, RoleOwned};
use crate::time::WallTime;

/// Longest name of an agent's program, in bytes: "Claude".
pub const PROGRAM_NAME_MAX: usize = 32;
/// Longest address of another PC, in bytes: "ann@build-1.example.org".
pub const PC_MAX: usize = 253;
/// Most grants this PC keeps.
pub const KEPT_GRANTS_MAX: usize = 64;
/// Longest text of why the kept grants do not count, in bytes.
pub const KEPT_TROUBLE_MAX: usize = 1024;

/// Whether a person's yes to a call can be kept on this PC.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum Keeps<'i> {
    /// It can, for this program: every agent of it on the PC the caller runs on.
    For {
        /// The program's name.
        program: MaxLen<&'i str, PROGRAM_NAME_MAX>,
    },
    /// It cannot.
    Not {
        /// Why.
        why: NotKept,
    },
}

/// Why a yes is not kept on this PC.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum NotKept {
    /// It asks each time.
    EachTime,
    /// A rule of the policy that a person wrote asks about it.
    OwnRule,
    /// It does not say all that it does.
    Undeclared,
    /// It makes a permanent change, or weakens a protection.
    Permanent,
    /// Only Claude, Codex and Gemini in a tile of the app get a grant for always: another program could take any name.
    NoAgent,
    /// The device has no serial number, so another one could take its place.
    Device,
    /// The app keeps no files here.
    NoFiles,
    /// Another Scopewright is writing the list; try again.
    Busy,
    /// The list could not be written.
    Disk,
    /// It shows what is private, or puts another release in place, so a yes to it is never for always.
    Guarded,
}
ww_api::api_error!(NotKept);

/// A grant kept on this PC: the program runs calls with these effects unasked, or reads files, in every project, until a
/// person takes it back.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeptGrant<'i> {
    /// Its id until the app ends; `actors.revoke` takes it back by this.
    pub id: GrantId,
    /// The program's name: "Claude".
    pub program: MaxLen<&'i str, PROGRAM_NAME_MAX>,
    /// The other PC the program runs on, as the person started it there; `None` for this one. A grant for one PC does not
    /// hold for the program on another.
    pub pc: Option<MaxLen<&'i str, PC_MAX>>,
    /// The hub's key of the only device it covers, under any role; `None` for commands of the app.
    pub device: Option<DeviceKey<'i>>,
    /// The role that device had when it was granted.
    pub role: Option<Role<'i>>,
    /// It covers the reading of any file of this PC, for the program on another one, and nothing else: it has no effects.
    pub files: bool,
    /// The effects it covers.
    pub effects: Effects,
    /// When a person gave it.
    pub given: WallTime,
    /// When a call last ran on it, to about an hour; `None` for one never used.
    pub used: Option<WallTime>,
}

/// What this PC keeps.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeptGrants<'i> {
    /// The grants, the oldest first.
    pub grants: MaxLen<RefVec<'i, KeptGrant<'i>>, KEPT_GRANTS_MAX>,
    /// Why none counts although there may be some, with the file; `None` while the list reads.
    pub trouble: Option<MaxLen<&'i str, KEPT_TROUBLE_MAX>>,
}
