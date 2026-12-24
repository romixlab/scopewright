//! A decoder at work, in a worker process or in the app: a crash or a hang ends it alone.

use crate::pass::DecodeError;
use std::sync::Arc;
use sw_decode_api::DecoderKind;
use sw_link::ANSWER_MAX;
#[cfg(target_arch = "wasm32")]
use sw_link::Engine;
use sw_link::{StepOwned, WorkOwned};
use ww_si::Millis;
#[cfg(not(target_arch = "wasm32"))]
use {
    crate::apart::Apart,
    std::path::PathBuf,
    std::sync::{Mutex, PoisonError},
    sw_link::{Worker, WorkerError},
};

/// The file of the worker's program, beside the app's own; a release folder holds both.
#[cfg(not(target_arch = "wasm32"))]
pub const WORKER_FILE: &str = if cfg!(windows) { "sw_worker.exe" } else { "sw_worker" };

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
    /// The worker beside the app's program; the app where programs have no place.
    fn here() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(app) = std::env::current_exe() {
            return Self::Worker(app.with_file_name(WORKER_FILE));
        }
        Self::App
    }
}

/// What runs the decoders of the app, one for all of them.
#[derive(Debug)]
pub struct Host {
    /// Where they run.
    pub place: Place,
    /// How long one may take for a batch; past it, it hangs and is stopped.
    pub patience: Millis<u32>,
    /// Those that hung in the app, by their ids: a thread cannot be stopped, so none gets a second one.
    #[cfg(not(target_arch = "wasm32"))]
    hung: Mutex<Vec<String>>,
}

impl Default for Host {
    /// In the worker beside the app's program, with [ANSWER_MAX] for a batch.
    fn default() -> Self {
        Self::new(Place::here(), ANSWER_MAX)
    }
}

impl Host {
    /// In `place`, with `patience` for a batch.
    pub fn new(place: Place, patience: Millis<u32>) -> Self {
        Self {
            place,
            patience,
            #[cfg(not(target_arch = "wasm32"))]
            hung: Mutex::default(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Host {
    /// Whether decoder `id` hung in the app.
    pub(crate) fn has_hung(&self, id: &str) -> bool {
        self.hung.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|hung| hung == id)
    }

    /// Notes that decoder `id` hangs in the app.
    pub(crate) fn hangs(&self, id: &str) {
        let mut hung = self.hung.lock().unwrap_or_else(PoisonError::into_inner);
        if !hung.iter().any(|known| known == id) {
            hung.push(id.to_owned());
        }
    }
}

/// What a decoder made of a batch.
pub(crate) struct Fed {
    pub(crate) step: StepOwned,
    /// What of the batch it was not fed yet, as what it made of the first part fills a step.
    pub(crate) rest: Vec<WorkOwned>,
}

impl From<StepOwned> for Fed {
    fn from(step: StepOwned) -> Self {
        Self { step, rest: Vec::new() }
    }
}

impl From<(StepOwned, &[WorkOwned])> for Fed {
    fn from((step, rest): (StepOwned, &[WorkOwned])) -> Self {
        Self { step, rest: rest.to_vec() }
    }
}

/// A decoder made, where it runs.
pub(crate) enum Running {
    #[cfg(not(target_arch = "wasm32"))]
    App {
        decoder: Apart,
        /// Why no worker runs it, where one was to.
        instead: Option<WorkerError>,
    },
    /// The web has no threads to spare: a decoder that hangs there hangs the page.
    #[cfg(target_arch = "wasm32")]
    App { decoder: Engine },
    #[cfg(not(target_arch = "wasm32"))]
    Worker(Worker),
}

#[cfg(not(target_arch = "wasm32"))]
impl Running {
    /// Makes `kind` with `params` for `host`.
    pub(crate) fn start(kind: &Arc<DecoderKind>, params: &[u8], host: &Arc<Host>) -> Result<Self, DecodeError> {
        let instead = match &host.place {
            // a worker lacks what was made in the app
            _ if !kind.is_linked() => None,
            Place::App => None,
            Place::Worker(program) => match Worker::start(program, (&kind.about.id, params), host.patience) {
                Ok(worker) => return Ok(Self::Worker(worker)),
                Err(error @ (WorkerError::Start(_) | WorkerError::Refused(_))) => Some(error),
                // it crashed or hangs there: in the app it would do so too
                Err(error) => return Err(error.into()),
            },
        };
        let decoder = Apart::start(Arc::clone(kind), params, host)?;
        Ok(Self::App { decoder, instead })
    }

    /// Why it runs in the app though a worker was to run it.
    pub(crate) fn instead(&self) -> Option<String> {
        match self {
            Self::App { instead, .. } => instead.as_ref().map(ToString::to_string),
            Self::Worker(_) => None,
        }
    }

    /// Feeds it `batch`, or its first part; after an error it is not to be used again.
    pub(crate) fn feed(&mut self, batch: Vec<WorkOwned>) -> Result<Fed, DecodeError> {
        match self {
            Self::App { decoder, .. } => decoder.feed(batch),
            Self::Worker(worker) => Ok(worker.feed(batch)?.into()),
        }
    }

    /// Tells it that nothing more comes.
    pub(crate) fn finish(self) -> Result<StepOwned, DecodeError> {
        match self {
            Self::App { decoder, .. } => decoder.finish(),
            Self::Worker(worker) => Ok(worker.finish()?),
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Running {
    /// Makes `kind` with `params`.
    pub(crate) fn start(kind: &Arc<DecoderKind>, params: &[u8], _host: &Arc<Host>) -> Result<Self, DecodeError> {
        Ok(Self::App { decoder: Engine::new(Arc::clone(kind), params)? })
    }

    /// Nothing else was to run it.
    pub(crate) fn instead(&self) -> Option<String> {
        None
    }

    /// Feeds it `batch`, or its first part; after an error it is not to be used again.
    pub(crate) fn feed(&mut self, batch: Vec<WorkOwned>) -> Result<Fed, DecodeError> {
        let Self::App { decoder } = self;
        Ok(decoder.feed_part(&batch)?.into())
    }

    /// Tells it that nothing more comes.
    pub(crate) fn finish(self) -> Result<StepOwned, DecodeError> {
        let Self::App { decoder } = self;
        Ok(decoder.finish()?)
    }
}
