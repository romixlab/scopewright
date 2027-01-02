//! The demos of the command API (PLAT-60, PLAT-87), a script tried on a pretend dongle (SCR-1), and the stage a start page plays
//! on (SCR-13).
//!
//! Each works over a [DemoHost], the app that serves it. [open] and [reset] are the commands `session.demo` and
//! `session.reset_demo`, which come through the gate of that app first. [run] tries a script on an app of its own, and a
//! [StartStage] plays a page on another: both hold every call of their script to a closed list.

mod arm;
mod data;
mod dongle;
mod fill;
mod host;
mod marks;
mod open;
mod parts;
mod reset;
mod stage;
mod steps;
mod tried;

pub use data::{ExampleData, put_example_data};
pub use dongle::let_go;
pub use host::{DemoHost, DemoSession, Stays};
pub use open::open;
pub use reset::{reset, tour_of};
pub use stage::{
    COMMANDS_MAX, PASS, STAGE_DATA_MAX, STAGE_TILES_MAX, STAGE_TRACKS_MAX, StageDesk, StageShown, StageState, StageStop, StartStage,
};
pub use steps::DEMO_TASK;
pub use tried::run;

/// The gates inside, for the tests of an app that serves them.
#[cfg(feature = "test-support")]
pub mod gates {
    pub use crate::fill::{Allowed, BYTES_MAX, COMMANDS, Counts, Filling, TRACKS_MAX, filling};
    pub use crate::stage::{Meter, Metered, Scene};
    pub use crate::tried::{Demo, SCRIPT, Starter};
}
