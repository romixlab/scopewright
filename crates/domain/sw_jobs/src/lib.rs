//! A session's jobs: long commands run in the background, their progress and limits, and the analyses of tracks run as
//! jobs.
//!
//! [Jobs] lists a session's jobs; the analyses ([spectrogram], [bursts], [rate]) each write a result run of their own
//! over the track they read. A job sees its session through [Host], whose [Work] holds the jobs and the results.
//! [Bursts] and [Rate] are the eventfull producers the bursts and rate analyses run.

mod analysis;
pub mod bursts;
mod jobs;
mod producer;
pub mod rate;
#[cfg(not(target_arch = "wasm32"))]
pub mod spectrogram;
#[cfg(not(target_arch = "wasm32"))]
mod spectrograms;
mod work;

pub use jobs::{Busy, Ended, Jobs, Stop};
pub use producer::bursts::{BURST_CRATE, BURST_PATH, Burst, Bursts};
pub use producer::rate::Rate;
pub use work::{Host, Reply, Work, drop_of_runs};
