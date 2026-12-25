//! Ids of sessions, tapes, tracks, devices and sources.

use ww_api::prelude::*;

#[cfg(feature = "std")]
use crate::area::ShapePieceOwned;
use crate::area::{AreaId, SHAPE_PIECES_MAX, ShapePiece};
use crate::time::{SessionTime, TimeRange};

use eventfull_core::{EntryRef, ItemRef, RunId, TrackId};
use ww_si::Count;
use ww_si::units::Item;

/// Longest session name, in bytes.
pub const SESSION_NAME_MAX: usize = 64;
/// Longest role name, in bytes.
pub const ROLE_MAX: usize = 32;
/// Longest hub device key, in bytes.
pub const DEVICE_KEY_MAX: usize = 128;
/// Longest product name, in bytes.
pub const PRODUCT_MAX: usize = 32;
/// Longest tape name, in bytes.
pub const TAPE_NAME_MAX: usize = 64;
/// Longest path of a source in its device's API, in bytes.
pub const SOURCE_PATH_MAX: usize = 128;

/// A session: an open project in a tab or window.
///
/// The process numbers sessions from 1 and never reuses a number while it runs.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct SessionId(pub u32);

impl core::fmt::Display for SessionId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "session {}", self.0)
    }
}

/// A tape of a session: a named group of runs, numbered from 1 in its project.
///
/// A recording, the acts of a bench and a file opened each add a run, to tape 1 unless one starts a tape of its own.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct TapeId(pub u32);

impl core::fmt::Display for TapeId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "tape {}", self.0)
    }
}

/// A run of a tape: where a recording, the acts of a bench or a file went.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct TapeRun {
    /// The tape.
    pub tape: TapeId,
    /// The run, which the tape's tracks name.
    pub run: RunId,
}

/// A track of a run of a tape.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct TrackRef {
    /// The run the track is in.
    pub run: RunId,
    /// The track within the run.
    pub track: TrackId,
}

/// One channel of a series track: the left of a stereo sound, the only one of a mono track.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct SeriesChannel {
    /// The run the track is in.
    pub run: RunId,
    /// The series track.
    pub track: TrackId,
    /// The channel, from 0.
    pub channel: u16,
}

/// Two channels of series on one clock, drawn against each other: the XY view's x and y (TL-262). The two may be
/// channels of one track, such as the left and right of a stereo sound, or tracks of two runs, such as channels split
/// off one (TL-307).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct TrackPair {
    /// The channel drawn across.
    pub x: SeriesChannel,
    /// The channel drawn up.
    pub y: SeriesChannel,
}

/// A device role: "pw0", "pw1", also the device's mount name under `devices`.
///
/// ASCII letters, digits, '-' and '_', at most [ROLE_MAX] bytes; [role_is_valid] checks a text.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Hash))]
pub struct Role<'i>(pub MaxLen<&'i str, ROLE_MAX>);

/// Whether `text` is a valid role: 1 to [ROLE_MAX] bytes of ASCII letters, digits, '-' and '_'.
#[must_use]
pub fn role_is_valid(text: &str) -> bool {
    !text.is_empty() && text.len() <= ROLE_MAX && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// The hub's stable device key: `usb:<vid>:<pid>:<serial>[:<iface>]`, at most [DEVICE_KEY_MAX] bytes.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Hash))]
pub struct DeviceKey<'i>(pub MaxLen<&'i str, DEVICE_KEY_MAX>);

/// How a role finds its device.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RoleBinding<'i> {
    /// The role.
    pub role: Role<'i>,
    /// The product the role takes, "portwright": the first one to connect becomes pw0, the next pw1.
    pub product: MaxLen<&'i str, PRODUCT_MAX>,
    /// The device bound now; `None` while no matching device is connected.
    pub device: Option<DeviceKey<'i>>,
    /// The role takes only this device, saved in the layout and the project; unpinned, any device of the product.
    pub pinned: bool,
}

/// A source: one thing a widget is bound to and the Sources tree lists, "pw0 UART0".
///
/// The role plus a path in that device's API. A tape's own source has the role of the tape ("tape-2").
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Hash))]
pub struct SourceRef<'i> {
    /// The device or tape the source belongs to.
    pub role: Role<'i>,
    /// The path in the device's API: "uart[0]", "plug.pd".
    pub path: MaxLen<&'i str, SOURCE_PATH_MAX>,
}

/// What a command can point at.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum Target<'i> {
    /// A point in time.
    Time(SessionTime),
    /// A span of time.
    Range(TimeRange),
    /// One item of a track.
    Item(ItemRef),
    /// A whole track.
    Track(TrackRef),
    /// A comment, marker or other user item.
    Entry(EntryRef),
    /// A source.
    Source(SourceRef<'i>),
    /// `count` items of one track in a row, from `first`.
    Items {
        /// The first of them.
        first: ItemRef,
        /// How many, at least 1.
        count: Count<Item, u32>,
    },
    /// A stretch of time of one track.
    Stretch {
        /// The track.
        track: TrackRef,
        /// The stretch.
        range: TimeRange,
    },
    /// What the person drew around in a window (PLAT-79); the app alone numbers areas. A comment on one names the time
    /// it is about (TL-364), a link needs none.
    Area {
        /// The area.
        area: AreaId,
        /// The time it is about.
        at: Option<SessionTime>,
    },
    /// A shape on the lanes of a timeline (TL-12), a piece for each lane it crosses, at least one.
    Shape(MaxLen<RefVec<'i, ShapePiece<'i>>, SHAPE_PIECES_MAX>),
}

#[cfg(test)]
mod tests {
    use super::{ROLE_MAX, role_is_valid};

    #[test]
    fn roles_are_short_ascii_names() {
        assert!(role_is_valid("pw0"));
        assert!(role_is_valid("dut-left"));
        assert!(role_is_valid("b135b_2"));
        assert!(role_is_valid(&"a".repeat(ROLE_MAX)));
    }

    #[test]
    fn other_role_names_are_refused() {
        assert!(!role_is_valid(""));
        assert!(!role_is_valid(&"a".repeat(ROLE_MAX + 1)));
        assert!(!role_is_valid("PW 1"));
        assert!(!role_is_valid("PW-ä"));
        assert!(!role_is_valid("devices.pw0"));
    }
}
