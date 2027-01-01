//! A session's jobs: long commands run in the background, their progress and limits, and the analyses of tracks run as
//! jobs.
//!
//! [Jobs] lists a session's jobs; the analyses ([spectrogram], [bursts], [rate], [filter], [burst_groups], [operator], [scripted], [programmed]) each write a result run of their own
//! over the track they read. A job sees its session through [Host], whose [Work] holds the jobs and the results.
//! [Bursts] is the eventfull producer the bursts analysis runs; those that follow an events track, such as the rate,
//! read only the tracks [follows] accepts. A save writes each result's
//! recipe, and an opened project computes again the results it lacks the data of ([recipes]); a stale
//! result is computed again on demand ([recompute]), and a result lane takes another span ([respan]). [BurstDescriber] tells a
//! burst as text (AI-20). A track takes an analysis several times, a result lane each, whose [heads] name what
//! differs (TL-249); [lineage] tells the steps from a recording to a lane, and makes them again. Which lanes hold what an analysis reads is asked of [series].

mod analysis;
pub mod bands;
pub mod burst_groups;
pub mod bursts;
pub mod camera;
pub mod can;
pub mod charts;
mod describe;
mod describe_group;
pub mod fields;
pub mod filter;
mod follow;
pub mod heads;
pub mod heat_map;
mod jobs;
mod kinds;
pub mod lineage;
mod links;
mod offer;
pub mod offers;
pub mod operator;
pub mod packets;
pub mod program;
pub mod programmed;
pub mod rate;
pub mod recipes;
pub mod recompute;
mod record;
pub mod respan;
mod script;
pub mod scripted;
pub mod series;
#[cfg(not(target_arch = "wasm32"))]
pub mod spectrogram;
mod spectrogram_made;
#[cfg(not(target_arch = "wasm32"))]
pub mod spectrum;
pub mod views;
mod why;
mod words;
mod work;
pub mod xy;

pub use analysis::{adopt_unsaved, bound_unsaved, runs_over};
pub use describe::{BURST_CUT, BURST_WHOLE, BurstDescriber};
pub use describe_group::GroupedBurstDescriber;
pub use jobs::{Busy, Ended, Jobs, Stop};
#[cfg(not(target_arch = "wasm32"))]
pub use kinds::TASKS as ANALYSIS_TASKS;
pub use kinds::{drop_of_runs, fill, leave};
pub use links::{computing_unshown, handed};
pub use offer::{ANALYSE, OPERATORS, Offer};
pub use offers::Known;
pub use spectrogram_made::computed as spectrogram_computed;
pub use sw_producers::bursts::{BURST_CRATE, BURST_PATH, Burst, Bursts};
pub use sw_producers::follow::follows;
pub use why::{NoResult, without_result};
pub use work::{Host, Reply, Work};
