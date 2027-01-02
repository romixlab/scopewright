//! A layout as text (PLAT-9): one tree of windows, splits, tabs and tiles in KDL 2.0, which a person and a program read
//! and change.
//!
//! [write()] and [read] take the same [Layout](crate::Layout) as its file holds. What the shell keeps for itself alone is not in the text:
//! the numbers of its splits, and the fields of a tile's frame that stand at their default. [read] makes them anew.
//!
//! ```kdl
//! layout version=1 shell=4 tiles=7
//! project-window "/home/anna/pump.wwt" x=1920.0 y=0.0 width=1600.0 height=900.0
//! page timeline title="Timeline" {
//!     row {
//!         tile 0 "TimelinePanel" share=3.0
//!         tabs {
//!             tile 1 "EventTableWidget" {
//!                 shows {
//!                     bound track="pw0/uart[0]"
//!                 }
//!             }
//!             tile 2 "TerminalWidget" front=#true
//!         }
//!     }
//! }
//! ```
//!
//! A track is named by the role of its device and its path there, which [Tracks] finds in the project. A page or a shell
//! of a form not known here is kept whole, as its fields.

mod page;
mod page_read;
mod read;
mod safe;
mod value;
mod write;

pub use page::{frame_told, widget_told};
pub use read::{fill_version, read};
pub use safe::{AGENT_TILE, make_safe};
pub use write::write;
pub use ww_kdl::LineError;

use core::fmt;
use ww_si::Bytes;

/// Longest layout text read.
pub const TEXT_MAX: Bytes<u32> = Bytes::new(1 << 18);
/// Most blocks that stand in each other.
pub const DEPTH_MAX: u8 = 64;
/// Most tiles in one text, on all pages and in all windows.
pub const TILES_MAX: usize = 256;
/// Most windows in one text: those of projects and those of tiles popped out.
pub const TEXT_WINDOWS_MAX: usize = 64;

/// The version of the text form that [write] writes.
const VERSION: u32 = 1;
/// The version of the shell's arrangement that the text shows as a tree.
const SHELL: u64 = 4;

/// A track of the session's store, as a layout keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TrackAt {
    /// The record hash of the track's run.
    pub record: [u8; 16],
    /// The nonce of the track's run.
    pub nonce: u64,
    /// The track's id in its run.
    pub track: u64,
}

impl fmt::Display for TrackAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}-{:x}-{:x}", u128::from_be_bytes(self.record), self.nonce, self.track)
    }
}

impl TrackAt {
    /// The track [Display](fmt::Display) wrote as `text`.
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('-');
        let (record, nonce, track) = (parts.next()?, parts.next()?, parts.next()?);
        let number = |hex: &str| u64::from_str_radix(hex, 16).ok();
        (record.len() == 32 && parts.next().is_none()).then_some(())?;
        Some(Self {
            record: u128::from_str_radix(record, 16).ok()?.to_be_bytes(),
            nonce: number(nonce)?,
            track: number(track)?,
        })
    }

    /// The track that stands for one called `name` which the project has not: no run has its record, so a widget on it
    /// says that its track is not there. The same name gives the same track.
    #[must_use]
    pub fn missing(name: &str) -> Self {
        // FNV-1a: equal on every PC and in every version, which the standard hasher is not
        let nonce = name
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
        Self { record: *b"layout:no-track!", nonce, track: 0 }
    }
}

/// The tracks of a project by name: the role of a device, "/" and the path there, or the name of a lane without a device.
pub trait Tracks {
    /// What `track` is called.
    fn name_of(&self, track: TrackAt) -> Option<String>;

    /// The track called `name` now.
    fn find(&self, name: &str) -> Option<TrackAt>;

    /// Whether the project has this very track.
    fn holds(&self, track: TrackAt) -> bool;
}

/// A project without tracks.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoTracks;

impl Tracks for NoTracks {
    fn name_of(&self, _track: TrackAt) -> Option<String> {
        None
    }

    fn find(&self, _name: &str) -> Option<TrackAt> {
        None
    }

    fn holds(&self, _track: TrackAt) -> bool {
        false
    }
}
