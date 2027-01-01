//! The job of a program: started on a thread with a runtime of its own, watched, stopped and brought to one run.

use crate::ports::{input_for, plain};
use crate::results::{Named, ResultRuns};
use crate::{Pipeline, part, settings};
use core::any::Any;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use eventfull_feed_api::HowOwned;
use eventfull_feed_store::{StoreRuns, StoreTrack};
use eventfull_pipeline_api::RequestOwned;
use eventfull_pipeline_client::PipelineProgram;
use eventfull_pipeline_host::{Ended, HostError, Job, JobHandle, Place, Policy, Programs, State, View, offered};
use std::error::Error;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::RunId;
use sw_capture::eventfull_store::{Pressure, Store};
use sw_jobs::program::ProgramJob;
use sw_modules::{PipelineModule, StartedBy, StartedPipeline, Stopping};
use tokio::sync::oneshot;
use wire_weaver::call::BoxFuture;
use ww_si::Count;
use ww_tape::{ItemNum, TrackDefOwned, TrackNum};

/// The name of the thread a job runs on.
const THREAD: &str = "sw-program";
/// How often a job is asked to stop and tells how far it is.
const LOOK: Duration = Duration::from_millis(100);

/// What a job comes to: its run, none once it was stopped, or why it has none.
type Outcome = Result<Option<RunId>, String>;

/// Runs `job` of `pipeline` on a thread of its own. It ends too when nobody waits for it any more.
pub(crate) fn run(pipeline: Pipeline, job: ProgramJob) -> BoxFuture<'static, Outcome> {
    Box::pin(async move {
        let (tell, told) = oneshot::channel::<Outcome>();
        let work = move || {
            let outcome = on_runtime(&pipeline, &job, &|| job.stop.asked() || tell.is_closed());
            // nobody waits for it once the session is gone
            drop(tell.send(outcome));
        };
        let begun = std::thread::Builder::new().name(THREAD.to_owned()).spawn(work);
        begun.map_err(|error| format!("no thread starts for the program: {error}"))?;
        told.await.map_err(|error| format!("the work around the program broke off: {error}"))?
    })
}

/// Runs `job` of `pipeline` to its end on this thread, or until it is `stopped`.
fn on_runtime(pipeline: &Pipeline, job: &ProgramJob, stopped: &dyn Fn() -> bool) -> Outcome {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build();
    let runtime = runtime.map_err(|error| format!("no runtime starts for the program: {error}"))?;
    let Some((store, run)) = given(job, stopped)? else {
        return Ok(None);
    };
    let (request, runs) = prepared(pipeline, job, (store, run))?;
    let over = Arc::new(AtomicBool::new(false));
    let by = if job.by_person { StartedBy::Person } else { StartedBy::Other };
    let (starts, is_ended) = Starts::of((Arc::clone(&pipeline.module), by), Arc::clone(&over));
    // what a crash, a hang and a broken contract come to is the policy's: a few new starts, then a reason
    let (work, handle) = Job::new(Place::Program(starts), request, runs, Policy::default());
    let stopped = || stopped() || is_ended();
    let watched = watch(&handle, job, (&stopped, &over));
    let ended = runtime.block_on(futures_lite::future::or(work.run(), watched));
    outcome(ended, over.load(Ordering::Acquire))
}

/// The store and the run the program reads: those of the input, or a copy of the part it is given. `None` once `stopped`.
fn given(job: &ProgramJob, stopped: &dyn Fn() -> bool) -> Result<Option<(Arc<Store>, RunId)>, String> {
    let store = job.captures.store();
    let Some(span) = job.read else {
        return Ok(Some((Arc::clone(store), job.input.run)));
    };
    (job.tell)(None, "copies the part of the track");
    part::copied(store, job.input, (span, stopped)).map_err(|error| format!("the part of the track is not copied: {}", said(&*error)))
}

/// The request of `job` and its runs, which read run `run` of `store` and write into the project.
fn prepared(pipeline: &Pipeline, job: &ProgramJob, (store, run): (Arc<Store>, RunId)) -> Result<(RequestOwned, ResultRuns), String> {
    let info = &pipeline.info;
    let def = definition(job)?;
    let place = input_for(info, &def)?;
    let input = StoreTrack {
        number: TrackNum::MIN,
        run,
        id: job.input.track,
        first_item: ItemNum::ZERO,
        known_to: None,
    };
    let (begin, has_room) = (Arc::clone(&job.begin), Arc::clone(&job.has_room));
    let runs = StoreRuns::new(store, vec![input], Pressure::Everything, move || begin())
        .with_output(Arc::clone(job.captures.store()))
        .with_room(move |bytes| has_room(Count::new(bytes.get())));
    let named = Named::new(job, &def, (&pipeline.module.id, &info.id));
    let runs = ResultRuns { runs, named: Arc::new(named) };
    let mut counts = vec![0; info.inputs.len()];
    if let Some(count) = counts.get_mut(place) {
        *count = 1;
    }
    let request = RequestOwned {
        pipeline: info.id.clone(),
        settings: settings::values(&pipeline.module.groups, &info.settings, &job.settings)?,
        tracks: offered(&runs, &counts).map_err(|error| said(&error))?,
        on: info.outputs.iter().map(|output| output.on || !output.optional).collect(),
        wait_max: None,
    };
    request.check(info).map_err(|breach| format!("the program cannot be given the track: {breach}"))?;
    Ok((request, runs))
}

/// The definition of the input of `job`.
fn definition(job: &ProgramJob) -> Result<TrackDefOwned, String> {
    let described = job.captures.store().described(job.input.run);
    let described = described.map_err(|error| format!("the track does not read: {error}"))?;
    described.track_by_id(job.input.track).cloned().ok_or_else(|| "the track is not there".to_owned())
}

/// Tells how far the job of `handle` is and stops it once `stopped`, for as long as it runs.
async fn watch(handle: &JobHandle, job: &ProgramJob, (stopped, over): (&dyn Fn() -> bool, &AtomicBool)) -> Result<Ended, HostError> {
    let mut last = None;
    loop {
        if stopped() && !over.swap(true, Ordering::AcqRel) {
            handle.stop();
        }
        let view = handle.view();
        let told = (view.done, phase(&view));
        if last.as_ref() != Some(&told) {
            (job.tell)(told.0, &told.1);
            last = Some(told);
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// What the job of `view` does, in words.
fn phase(view: &View) -> String {
    let doing = match view.state {
        State::Starts => "starts the program",
        State::Runs | State::Over(_) => "the program works",
    };
    match view.restarts {
        0 => doing.to_owned(),
        restarts => format!("{doing}, started again {restarts} times after it failed"),
    }
}

/// What a job that `ended` comes to, `is_stopped` where it was asked to stop.
fn outcome(ended: Result<Ended, HostError>, is_stopped: bool) -> Outcome {
    let failed = |why: &str| Err(format!("the program gave no whole result: \"{}\"", plain(why)));
    match ended {
        Ok(Ended { runs, how: HowOwned::Finished }) => {
            let run = runs.last().map(|run| RunId { record: run.record, nonce: run.nonce });
            run.map(Some).ok_or_else(|| "the program ended without a result".to_owned())
        }
        Ok(Ended { how: HowOwned::Failed(why), .. }) if !is_stopped => failed(&why),
        Err(error) if !is_stopped => failed(&said(&error)),
        Ok(_) | Err(_) => Ok(None),
    }
}

/// `error` with its causes, in one line.
pub(crate) fn said(error: &(dyn Error + 'static)) -> String {
    let mut text = error.to_string();
    for cause in core::iter::successors(error.source(), |cause| (*cause).source()) {
        let cause = cause.to_string();
        // some errors tell their cause themselves
        if !text.contains(&cause) {
            text.push_str(": ");
            text.push_str(&cause);
        }
    }
    text
}

/// Whether the program that runs is to end.
pub(crate) type IsEnded = Box<dyn Fn() -> bool + Send>;

/// Starts the program of a job anew, one at a time.
pub(crate) struct Starts {
    module: Arc<PipelineModule>,
    by: StartedBy,
    /// Set once the job is to end: a start that waits gives up.
    over: Arc<AtomicBool>,
    /// Whether the program that runs is to end.
    stopped: Arc<Mutex<Option<Stopping>>>,
    /// What the program that runs holds, such as its place among those that run at once.
    held: Option<Box<dyn Any + Send>>,
}

impl Starts {
    /// Starts of `module` for `by`, which give up once `over` is set. What is second says whether the program that runs is to
    /// end.
    pub(crate) fn of((module, by): (Arc<PipelineModule>, StartedBy), over: Arc<AtomicBool>) -> (Self, IsEnded) {
        let stopped = Arc::new(Mutex::new(None::<Stopping>));
        let starts = Self { module, by, over, stopped: Arc::clone(&stopped), held: None };
        // the program that runs says so too: one that Scopewright withdraws meanwhile ends as by a stop
        let is_ended = move || stopped.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|stopped| stopped());
        (starts, Box::new(is_ended))
    }
}

impl Programs for Starts {
    async fn start(&mut self) -> Result<PipelineProgram, HostError> {
        // the one before is gone, and its place is free for the next
        self.held = None;
        let (module, by, over) = (Arc::clone(&self.module), self.by, Arc::clone(&self.over));
        let stopping: Stopping = Arc::new(move || over.load(Ordering::Acquire));
        let started = tokio::task::spawn_blocking(move || module.start_for(by, stopping)).await;
        let started = started.map_err(|error| HostError::Program(Box::new(error)))?;
        let StartedPipeline { program, held, stopped } = *started.map_err(HostError::Program)?;
        self.held = Some(held);
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner) = Some(stopped);
        Ok(program)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ended(how: HowOwned) -> Result<Ended, HostError> {
        Ok(Ended { runs: Vec::new(), how })
    }

    #[test]
    fn a_failure_quotes_the_words_of_the_program_as_its_own() {
        let why = HowOwned::Failed("no \"start\"\nbit".to_owned());
        let told = outcome(ended(why), false).expect_err("it failed");
        assert_eq!(told, "the program gave no whole result: \"no 'start' bit\"");
    }

    #[test]
    fn a_stopped_job_has_no_result_and_no_reason() {
        assert_eq!(outcome(ended(HowOwned::Cancelled), true), Ok(None));
        assert_eq!(
            outcome(ended(HowOwned::Failed("it was cut short".to_owned())), true),
            Ok(None),
            "it ended so when it was stopped"
        );
    }

    #[test]
    fn a_whole_job_without_a_run_says_so() {
        assert!(outcome(ended(HowOwned::Finished), false).is_err(), "nothing would show");
    }
}
