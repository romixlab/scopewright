//! Connections between Scopewright processes over wire_weaver byte streams: decoder workers here or on another
//! machine, later a session served elsewhere.
//!
//! A host and a worker speak over any byte stream: each message is one [frame], the host asks, the worker answers each
//! [Request] with one [Answer]. [serve] is the worker's side; [Worker] starts one as a process of this machine. Both
//! sides run a decoder through [Engine], so it behaves the same in the app and in a worker.

mod engine;
pub mod frame;
mod message;
pub mod script;
mod serve;
#[cfg(not(target_arch = "wasm32"))]
mod worker;

pub use engine::{Engine, EngineError};
pub use message::{
    Answer, AnswerOwned, BATCH_BYTES_MAX, BATCH_MAX, DECODER_MAX, ITEM_MAX, PARAMS_MAX, PUTS_MAX, Put, PutOwned, REASON_MAX, Request,
    RequestOwned, Step, StepOwned, Work, WorkOwned, reason,
};
pub use serve::{ServeError, serve};
#[cfg(not(target_arch = "wasm32"))]
pub use worker::{Worker, WorkerError};

/// How much memory the decoder of a worker may take: as much as a script (SCR-1).
pub const MEMORY_MAX: ww_si::Bytes<u64> = ww_si::Bytes::new(256_000_000);

/// The file of the worker's program, beside the app's own; a release folder holds both.
#[cfg(not(target_arch = "wasm32"))]
pub const WORKER_FILE: &str = if cfg!(windows) { "sw_worker.exe" } else { "sw_worker" };

/// How long a decoder may take for one answer, unless its host says otherwise; past it, it hangs.
pub const ANSWER_MAX: ww_si::Millis<u32> = ww_si::Millis::new(30_000);
/// How long a decoder takes more items of a batch before it answers for those it took. The rest of [ANSWER_MAX] is for
/// its last one.
pub const PART_TIME_MAX: ww_si::Millis<u32> = ww_si::Millis::new(1_000);
