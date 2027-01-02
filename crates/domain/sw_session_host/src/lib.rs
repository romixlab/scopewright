//! The process side of the open sessions: their clock and background work, which are open and bound to whom, which
//! records each stream, how fast each store fills.
//!
//! A process gives its [Clock] and its [Tasks]: [SystemClock] and [Threads] in the app, others in a test.
//! [sessions::Sessions] keeps the sessions open in the process and the session each connection acts on;
//! [recorders::Recorders] says which session records each device stream; [fill::Fill] forecasts when a session's
//! store in RAM reaches its limit; [feed::Feed] tells its readers what changed in a session. [mounts::Devices] holds the devices under their roles,
//! [device_clock::FollowedClock] the clock of one that is recorded. [calls] refuses a bad call and [latest] streams a value whose last state counts.
//! [at_once] bounds how many calls work at a time; [asked] stops the work of one nobody waits for.
//! `sw_commands` builds each area of the command API on these.

pub mod asked;
pub mod at_once;
pub mod calls;
#[cfg(not(target_arch = "wasm32"))]
mod clock;
#[cfg(target_arch = "wasm32")]
mod clock_web;
pub mod device_clock;
pub mod feed;
pub mod fill;
#[cfg(feature = "test-support")]
mod held_tasks;
pub mod host;
pub mod latest;
pub mod lock;
pub mod logged;
pub mod mounts;
#[cfg(not(target_arch = "wasm32"))]
pub mod new_file;
pub mod nudge;
#[cfg(target_arch = "wasm32")]
pub mod page;
pub mod project_settings;
pub mod recorders;
pub mod sessions;
mod tasks;
pub mod unbuilt;

#[cfg(not(target_arch = "wasm32"))]
pub use clock::SystemClock;
#[cfg(target_arch = "wasm32")]
pub use clock_web::SystemClock;
#[cfg(feature = "test-support")]
pub use held_tasks::HeldTasks;
pub use host::{Clock, Tasks};
pub use project_settings::ProjectSettings;
pub use tasks::Threads;
