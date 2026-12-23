//! A decoder at work, in the app or in a worker process: a crash ends it alone.

use crate::pass::DecodeError;
use std::panic::{AssertUnwindSafe, catch_unwind};
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use sw_decode_api::DecoderKind;
#[cfg(not(target_arch = "wasm32"))]
use sw_link::Worker;
use sw_link::{Engine, EngineError, StepOwned, WorkOwned};

/// The program of the worker, beside the app's own.
#[cfg(not(target_arch = "wasm32"))]
const WORKER: &str = "sw_worker";

/// Where a decoder runs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Place {
    /// In the app's own process.
    #[default]
    App,
    /// In a process of its own, this worker program; in the app where it does not start or lacks the decoder.
    #[cfg(not(target_arch = "wasm32"))]
    Worker(PathBuf),
}

impl Place {
    /// The worker beside the app's program; the app where there is none.
    pub fn here() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(app) = std::env::current_exe() {
            let worker = app.with_file_name(format!("{WORKER}{}", std::env::consts::EXE_SUFFIX));
            if worker.is_file() {
                return Self::Worker(worker);
            }
        }
        Self::App
    }
}

/// A decoder made, where it runs.
pub(crate) enum Running {
    App(Engine),
    #[cfg(not(target_arch = "wasm32"))]
    Worker(Worker),
}

impl Running {
    /// Makes `kind` with `params` in `place`.
    pub(crate) fn start(kind: &'static DecoderKind, params: &[u8], place: &Place) -> Result<Self, DecodeError> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Place::Worker(program) = place
            && let Ok(worker) = Worker::start(program, kind.about.id, params)
        {
            return Ok(Self::Worker(worker));
        }
        #[cfg(target_arch = "wasm32")]
        let Place::App = place;
        guarded(|| Engine::new(kind, params)).map(Self::App)
    }

    /// Feeds it `batch`; after an error it is not to be used again.
    pub(crate) fn feed(&mut self, batch: Vec<WorkOwned>) -> Result<StepOwned, DecodeError> {
        match self {
            Self::App(engine) => guarded(|| engine.feed(&batch)),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Worker(worker) => Ok(worker.feed(batch)?),
        }
    }

    /// Tells it that nothing more comes.
    pub(crate) fn finish(self) -> Result<StepOwned, DecodeError> {
        match self {
            Self::App(engine) => guarded(|| engine.finish()),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Worker(worker) => Ok(worker.finish()?),
        }
    }
}

/// Runs `work` of a decoder in the app; a panic in it is an error.
fn guarded<T>(work: impl FnOnce() -> Result<T, EngineError>) -> Result<T, DecodeError> {
    // the decoder a panic leaves half changed is dropped: the pass uses it no more
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(done) => Ok(done?),
        Err(_panic) => Err(DecodeError::Crashed),
    }
}
