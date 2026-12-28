//! Scripts tied to places of a project's timeline (SCR-13): when play starts each, what the person agreed to, and how
//! each went.
//!
//! The timeline tells once how it plays ([Course]). From that the [Engine] reckons when each entry is due, and one task per
//! project that plays ([follow]) starts them. A slow frame of the window delays none.

mod agreed;
mod ahead;
mod area;
mod armed;
mod bench;
mod check_runs;
mod check_said;
mod checks;
mod course;
mod engine;
#[cfg(any(test, feature = "test-support"))]
mod fake;
mod follow;
mod list;
pub mod report;
mod stage;
mod start;
mod stretch;
mod track;
mod whereabouts;

pub use area::EntriesArea;
pub use armed::{read_by, recording};
pub use bench::reported as bench_reported;
pub use checks::{
    Analysed, ComputedPart, LaneCheck, follow as checks_follow, found as checks_found, reading as checks_reading,
    run_again as run_checks_again,
};
pub use course::{Course, OFF_COURSE_MAX};
pub use engine::{Due, Engine, Entry, Left, LeftWhy, Met};
#[cfg(any(test, feature = "test-support"))]
pub use fake::{FakePlay, FakeStage};
pub use follow::{Stage, follow};
pub use list::listed;
pub use stage::{TrackHost, play_told};
pub use start::{StartArea, StartDesk, StartHost, StartKeeper, Tried, checked_page};
pub use track::{By, NotStarted, Step, Track, Tracks};
