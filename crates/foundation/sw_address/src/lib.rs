//! The link to a place in a recording as text (PLAT-86): `scopewright:place?v=1&project=…&track=I2C1&at=12.4..13.1`.
//!
//! [Place] is what a link names, [Place::text] writes it and [read] reads one. The keys, in the order they are written:
//!
//! | Key | Value |
//! |---|---|
//! | `v` | the version of the form, [VERSION] |
//! | `project` | the project's id, 32 hex digits; the only key that is required |
//! | `name` | the project's name |
//! | `track` | the track's name, as its lane has it |
//! | `track-id` | the run's record, its nonce and the track's id, in hex with dots between |
//! | `clock` | `utc`, or the key of the clock that `at` and `view` count on, 16 hex digits |
//! | `at` | a time, or two with `..` between: seconds on the clock, or a moment such as `2026-12-31T10:00:00Z` on `utc` |
//! | `view` | the range the timeline shows, written as `at` |
//! | `item` | the number of an item on the track, from 0 |
//! | `layout` | the name of a layout |
//! | `path` | the project's path on the PC that made the link |
//!
//! Texts are percent-encoded UTF-8. A later version adds keys, and raises `v` only when a key means something else. A
//! reader takes what it knows and says the rest in a [Note]. A link comes from anyone: everything in it is bounded, and
//! [check_path] says which path may be opened.

#![no_std]

extern crate alloc;

mod path;
mod read;
mod time;
mod words;
mod write;

pub use path::{PathRefused, System, check_path};
pub use read::{AddressError, Note, Read, is_address, read};

use alloc::string::String;
use sw_api_types::{LAYOUT_NAME_MAX, PROJECT_PATH_MAX, ProjectId, TrackRef};
use ww_si::units::Item;
use ww_si::{Index, Nanos};

/// The version of the form that this crate writes.
pub const VERSION: u32 = 1;
/// The scheme of the links, which the installers register.
pub const SCHEME: &str = "scopewright";
/// What follows the scheme in a link to a place.
pub(crate) const PLACE: &str = "place";
/// Longest link, in bytes.
pub const ADDRESS_MAX: usize = 8192;
/// Longest name of a project or a track in a link, in bytes.
pub const NAME_MAX: usize = 256;
/// Most notes a reader keeps of one link.
pub const NOTES_MAX: usize = 8;

/// A place in a recording, as a link names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The project.
    pub project: ProjectId,
    /// The project's name as the link was made, at most [NAME_MAX] bytes; empty when the link has none.
    pub name: String,
    /// The project's path on the PC that made the link, never checked here: [check_path].
    pub path: Option<String>,
    /// The track.
    pub track: Option<Track>,
    /// The time and what the view shows of it.
    pub time: Option<Time>,
    /// An item of the track.
    pub item: Option<Index<Item, u64>>,
    /// The layout by name.
    pub layout: Option<String>,
}

impl Place {
    /// The project `project` called `name`, and no place in it.
    pub fn of(project: ProjectId, name: &str) -> Self {
        Self {
            project,
            name: words::cut(name, NAME_MAX),
            path: None,
            track: None,
            time: None,
            item: None,
            layout: None,
        }
    }
}

/// A track, as a link names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// The name of its lane, at most [NAME_MAX] bytes; empty when the link has none.
    pub name: String,
    /// The track itself; `None` in a link that has only the name.
    pub at: Option<TrackRef>,
}

/// A time, as a link names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Time {
    /// The clock both spans count on.
    pub clock: Clock,
    /// The time or range the link is about.
    pub at: Option<Span>,
    /// What the timeline shows.
    pub view: Option<Span>,
}

/// The clock of a link's times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clock {
    /// UTC, from the Unix epoch.
    Utc,
    /// The clock with this key, which the runs of a recording count on.
    Run(ClockId),
}

/// The key of a clock of a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockId(pub u64);

/// A time from `from` to `to`, never before it; a moment when both are the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    from: Nanos<i64>,
    to: Nanos<i64>,
}

impl Span {
    /// The span between `from` and `to`; `None` when it ends before it starts.
    pub fn new(from: Nanos<i64>, to: Nanos<i64>) -> Option<Self> {
        (from <= to).then_some(Self { from, to })
    }

    /// Its start.
    pub const fn from(self) -> Nanos<i64> {
        self.from
    }

    /// Its end.
    pub const fn to(self) -> Nanos<i64> {
        self.to
    }
}

const _: () = assert!(
    3 * (PROJECT_PATH_MAX + LAYOUT_NAME_MAX + 2 * NAME_MAX) + 512 <= ADDRESS_MAX,
    "the longest texts, percent-encoded, fit a link"
);
