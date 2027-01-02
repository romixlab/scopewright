//! Scripts tied to places of a project's timeline (SCR-13): when play starts each, what the person agreed to, and how
//! each went.
//!
//! The timeline tells once how it plays ([Course]). From that the [Engine] reckons when each entry is due, and one task per
//! project that plays ([follow]) starts them. A slow frame of the window delays none.
//!
//! A recording starts others (`armed`), some once an item of it matches their condition (`on_item`, SCR-15).

mod agreed;
mod ahead;
mod area;
mod armed;
mod arming;
mod bench;
mod bench_state;
mod check_runs;
mod check_said;
mod checks;
mod course;
mod engine;
mod entries;
#[cfg(any(test, feature = "test-support"))]
mod fake;
mod follow;
mod host;
mod list;
mod on_item;
pub mod report;
mod stage;
mod start;
mod stretch;
mod track;
mod whereabouts;

pub use armed::{ACTS_PER_MINUTE, ACTS_PER_MINUTE_MAX, read_by, recording};
pub use bench::reported as bench_reported;
pub use checks::{LaneCheck, follow as checks_follow, found as checks_found, reading as checks_reading, run_again as run_checks_again};
pub use course::{Course, OFF_COURSE_MAX};
pub use engine::{Due, Engine, Entry, Left, LeftWhy, Met};
pub use entries::EntriesArea;
#[cfg(any(test, feature = "test-support"))]
pub use fake::{FakePlay, FakeStage};
pub use follow::{Stage, follow};
pub use host::{Analysed, ComputedPart, TrackHost};
pub use list::listed;
pub use stage::play_told;
pub use start::{StartArea, StartDesk, StartHost, StartKeeper, Tried, checked_page};
pub use track::{By, NotStarted, Step, Track, Tracks};
