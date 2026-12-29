//! The app's own readers in the worker's process, called as any module of readers is (DATA-15).

use super::error::{ImportError, nonsense};
use super::lane::Lane;
use super::message::{AnswerOwned, ReaderCallOwned, ReaderSaidOwned, RequestOwned, VERSION};
use core::future::poll_fn;
use core::task::Poll;
use eventfull_feed_api::NoFeed;
use eventfull_reader_api::{FileHeadOwned, ReaderModule, RecognisedOwned, RequestOwned as ReadRequestOwned, StepOwned, WantedOwned};
use eventfull_reader_module::Module;
use eventfull_table_api::{JobErrorOwned, JobId};
use std::sync::{Mutex, PoisonError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::*;

type Called<T> = Result<T, CallError<JobErrorOwned>>;

/// A module of readers at the other end of a [Lane]. Dropped, it ends the process.
///
/// An error of the lane is the [cause](Error::cause) of the call's error, as an [ImportError]. After one, no call is made
/// any more: what is left of the process is not asked again.
pub(crate) struct Away {
    id: String,
    /// The connection, until it fails.
    lane: Mutex<Option<Lane>>,
    /// What the contract wants to lend of itself: the app never asks it, it has the module in its list.
    itself: Module,
}

impl Away {
    /// The module `id` behind `lane`.
    pub(crate) fn new(id: &str, lane: Lane) -> Self {
        Self {
            id: id.to_owned(),
            lane: Mutex::new(Some(lane)),
            itself: sw_readers::built_in(),
        }
    }

    /// Does something with the lane; an error closes it.
    fn with<T>(&self, work: impl FnOnce(&mut Lane) -> Result<T, ImportError>) -> Result<T, Error> {
        let mut lane = self.lane.lock().unwrap_or_else(PoisonError::into_inner);
        let done = match lane.as_mut() {
            Some(open) => work(open),
            None => return Err(Error::unavailable("its process was ended before")),
        };
        done.map_err(|error| {
            *lane = None;
            Error::unavailable(error)
        })
    }

    async fn call(&self, call: ReaderCallOwned) -> Called<ReaderSaidOwned> {
        let module = MaxLen::new(self.id.clone()).map_err(too_long)?;
        let request = RequestOwned::Reader { contract: VERSION, module, call };
        self.with(|lane| lane.ask(&request))?;
        let said = poll_fn(|cx| match self.with(hear) {
            Ok(Some(said)) => Poll::Ready(Ok(said)),
            Ok(None) => {
                // the lane waited a moment itself; whoever polls looks whether to go on, then asks again
                cx.waker().wake_by_ref();
                Poll::Pending
            }
            Err(error) => Poll::Ready(Err(error)),
        });
        match said.await? {
            ReaderSaidOwned::Refused { error } => Err(CallError::Api(error)),
            ReaderSaidOwned::Broken { reason } => Err(Error::internal(reason.into_inner()).into()),
            said => Ok(said),
        }
    }

    /// The error of an answer to another call; it ends the process.
    fn other<T>(&self) -> Called<T> {
        let ended: Result<T, Error> = self.with(|_| Err(nonsense("it answers what it was not asked")));
        Ok(ended?)
    }

    async fn step(&self, call: ReaderCallOwned) -> Called<StepOwned> {
        match self.call(call).await? {
            ReaderSaidOwned::Stepped { step } => Ok(step),
            _ => self.other(),
        }
    }
}

/// The error of a call that does not fit into its message.
fn too_long(error: impl core::fmt::Display) -> Error {
    Error::internal(format!("the call does not fit into a message: {error}"))
}

/// The next answer of a reader; `None` when none came for a moment.
fn hear(lane: &mut Lane) -> Result<Option<ReaderSaidOwned>, ImportError> {
    match lane.hear()? {
        None => Ok(None),
        Some(AnswerOwned::Reader { said }) => Ok(Some(said)),
        Some(AnswerOwned::Refused { reason }) => Err(ImportError::Refused(reason.into_inner())),
        Some(_) => Err(nonsense("it answers what it was not asked")),
    }
}

impl ReaderModule for Away {
    type Module<'a> = <Module as ReaderModule>::Module<'a>;
    type Feed<'a> = NoFeed;

    fn module(&self) -> Self::Module<'_> {
        self.itself.module()
    }

    fn feed(&self) -> NoFeed {
        NoFeed::default()
    }

    async fn recognise(&self, _: &CallContext, head: FileHeadOwned) -> Called<RecognisedOwned> {
        match self.call(ReaderCallOwned::Recognise { head }).await? {
            ReaderSaidOwned::Recognised { guesses } => Ok(guesses),
            _ => self.other(),
        }
    }

    async fn begin(&self, _: &CallContext, request: ReadRequestOwned) -> Called<JobId> {
        match self.call(ReaderCallOwned::Begin { request }).await? {
            ReaderSaidOwned::Begun { job } => Ok(job),
            _ => self.other(),
        }
    }

    async fn take(&self, _: &CallContext, job: JobId) -> Called<StepOwned> {
        self.step(ReaderCallOwned::Take { job }).await
    }

    async fn give(&self, _: &CallContext, job: JobId, bytes: Vec<u8>) -> Called<StepOwned> {
        let bytes = MaxLen::new(bytes).map_err(too_long)?;
        self.step(ReaderCallOwned::Give { job, bytes }).await
    }

    async fn read(&self, _: &CallContext, job: JobId, wanted: WantedOwned) -> Called<StepOwned> {
        if !wanted.recordings.is_empty() {
            return Err(Error::internal("the lane to the worker carries no recordings").into());
        }
        let parts = MaxLen::new(wanted.parts).map_err(too_long)?;
        self.step(ReaderCallOwned::Read { job, parts }).await
    }

    async fn cancel(&self, _: &CallContext, job: JobId) -> Result<(), Error> {
        match self
            .call(ReaderCallOwned::Cancel { job })
            .await
            .map_err(|error| Error::unavailable(error.to_string()))?
        {
            ReaderSaidOwned::Cancelled => Ok(()),
            _ => self.with(|_| Err(nonsense("it answers what it was not asked"))),
        }
    }
}
