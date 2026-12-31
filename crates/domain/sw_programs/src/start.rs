//! The start of a program for one piece of work, and how many may run at once.

use crate::agreed::{Agreed, Signed};
use crate::places::{Places, read_list, read_switched};
use crate::signed::{SignedFiles, Trust};
use crate::{Work, told};
use core::time::Duration;
use eventfull_module_host::{AllowList, Grants, ModuleFile, Relay, Standing, StartError, Starter, closes_files};
use futures_lite::future::{block_on, or};
use std::io;
use std::sync::{Arc, Mutex};
use sw_modules::{StartedBy, Stopping};
use sw_session_host::lock::locked;
use sw_session_host::{Clock, Tasks};
use tokio::runtime::{Builder, Handle, Runtime};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use ww_si::{Bytes, Millis};

/// The name of the threads that serve the links to the programs.
const THREAD: &str = "sw-programs";
/// How many of them there are.
const THREADS: usize = 2;
/// The programs that may run at once, whatever their contract, each for one piece of work.
const RUNNING_MAX: usize = 8;
/// Those of them that agents, tools and scripts have together, so that the person always has a place.
const RUNNING_OF_OTHERS_MAX: usize = RUNNING_MAX / 2;
/// The memory a program gets without asking.
const MEMORY_DEFAULT: Bytes<u64> = Bytes::new(1 << 30);
/// The most memory a program gets.
const MEMORY_MAX: Bytes<u64> = Bytes::new(8 << 30);
/// Time between two looks at whether what a program works for is to stop.
const STOP_EVERY: Millis<u64> = Millis::new(50);

/// What the programs use of the process they belong to.
pub struct Process {
    /// Runs the looks for programs and the changes.
    pub tasks: Arc<dyn Tasks>,
    pub clock: Arc<dyn Clock>,
    /// Told after what is listed changed, on any thread.
    pub changed: Arc<dyn Fn() + Send + Sync>,
}

/// Why a program did not start. Each contract's side says it in its own words.
#[derive(Debug)]
pub enum StartFailed {
    /// It was to stop before it served.
    Stopped,
    /// It was refused or did not come up.
    Failed(Box<dyn core::error::Error + Send + Sync>),
}

impl StartFailed {
    fn of(cause: impl core::error::Error + Send + Sync + 'static) -> Self {
        Self::Failed(Box::new(cause))
    }

    fn because(why: impl Into<String>) -> Self {
        Self::of(io::Error::other(why.into()))
    }
}

/// A program to start: its files and grants as the look that found it read them, and what it is started for.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    pub file: &'a ModuleFile,
    pub known: &'a Grants,
    pub work: Work,
}

/// A program that serves one piece of work. Dropped, it is killed, and its place is free.
pub struct Running<P> {
    // dropped first: the link ends before its place is free
    program: P,
    stopped: watch::Receiver<bool>,
    _room: Room,
    /// The runtime its link runs on.
    _host: Arc<Host>,
}

/// What a program holds while it runs: its place among those that run at once, and the runtime of its link.
pub(crate) struct Held {
    _room: Room,
    _host: Arc<Host>,
}

impl<P> Running<P> {
    /// The program, and what it holds: for a job that ends the program itself. Drop the second after the first.
    pub(crate) fn split(self) -> (P, Held) {
        let Self { program, stopped: _, _room: room, _host: host } = self;
        (program, Held { _room: room, _host: host })
    }

    /// The program, through its contract's client.
    pub const fn program(&self) -> &P {
        &self.program
    }

    /// Ready once what it was started for is to stop.
    pub fn stopped(&self) -> impl Future<Output = ()> + Send + use<P> {
        until_stopped(self.stopped.clone())
    }
}

/// Starts the programs of this PC for one contract's side of them.
#[derive(Clone)]
pub struct Launch(pub(crate) Arc<Host>);

impl Launch {
    /// Starts `wanted` by `start`, the start of its contract's client, for `by`, and waits until it serves, as long as
    /// `stopping` does not say to stop. The person's permission is read again here: where it grants more than is known,
    /// nothing starts. It blocks: never call it on the thread of a window.
    ///
    /// # Errors
    ///
    /// [StartFailed]. Nothing is left running.
    pub fn start<P, F>(
        &self,
        wanted: Wanted<'_>,
        (by, stopping): (StartedBy, Stopping),
        start: impl FnOnce(&AllowList, &ModuleFile, &Starter) -> F + Send + 'static,
    ) -> Result<Running<P>, StartFailed>
    where
        P: Send + 'static,
        F: Future<Output = Result<P, StartError>> + Send + 'static,
    {
        self.0.start(wanted, (by, stopping), start)
    }
}

/// Starts programs, for any contract.
pub(crate) struct Host {
    pub(crate) process: Process,
    pub(crate) places: Places,
    relay: Relay,
    /// Whose signatures allow a program.
    pub(crate) trust: Trust,
    /// The runtime the links run on, made for the first program.
    runtime: Mutex<Option<Runtime>>,
    /// One permit for each program that runs.
    room: Arc<Semaphore>,
    /// One permit for each of them that no person started.
    room_of_others: Arc<Semaphore>,
    /// Looks for the programs and the list again, in the background.
    look_again: Box<dyn Fn() + Send + Sync>,
}

/// The place of a program that runs, free again once dropped.
struct Room {
    _of_all: OwnedSemaphorePermit,
    _of_others: Option<OwnedSemaphorePermit>,
}

impl Host {
    pub(crate) fn new(process: Process, places: Places, (relay, trust): (Relay, Trust), look_again: Box<dyn Fn() + Send + Sync>) -> Self {
        Self {
            process,
            places,
            relay,
            trust,
            runtime: Mutex::default(),
            room: Arc::new(Semaphore::new(RUNNING_MAX)),
            room_of_others: Arc::new(Semaphore::new(RUNNING_OF_OTHERS_MAX)),
            look_again,
        }
    }

    /// A place for a program that `by` starts, or why there is none.
    fn room(&self, by: StartedBy) -> Result<Room, StartFailed> {
        let take = |room: &Arc<Semaphore>, whose: &str| {
            Arc::clone(room)
                .try_acquire_owned()
                .map_err(|_full| StartFailed::because(format!("too many programs{whose} run already: wait for one to end")))
        };
        let of_others = match by {
            StartedBy::Person => None,
            StartedBy::Other => Some(take(&self.room_of_others, " of agents and scripts")?),
        };
        Ok(Room { _of_all: take(&self.room, "")?, _of_others: of_others })
    }

    fn handle(&self) -> io::Result<Handle> {
        let mut runtime = locked(&self.runtime);
        if runtime.is_none() {
            *runtime = Some(Builder::new_multi_thread().worker_threads(THREADS).thread_name(THREAD).enable_all().build()?);
        }
        Ok(runtime.as_ref().expect("made above").handle().clone())
    }

    fn starter(&self) -> Starter {
        Starter {
            relay: self.relay.clone(),
            work: self.places.work(),
            memory_default: MEMORY_DEFAULT,
            memory_max: MEMORY_MAX,
            start_max: Starter::START_MAX,
        }
    }

    /// The list of allowed programs as it is on the disk now, where it or the signature beside `wanted` still allows that. The
    /// person may have taken it back or turned it off since the look, the signature may be gone, or another Scopewright of theirs
    /// may have allowed more, which nobody here was asked about.
    fn allowing(&self, wanted: Wanted<'_>) -> Result<AllowList, StartFailed> {
        let Wanted { file, known, work } = wanted;
        let mut kept = Agreed::of(read_list(&self.places).map_err(StartFailed::because)?.list);
        if self.trust.is_signed(file) {
            // what the person turned off does not read: then no signature counts, as the look tells them
            let switched = read_switched(&self.places).ok();
            kept = kept.with(Signed {
                files: SignedFiles::one(file),
                switched,
                is_closed: closes_files(),
            });
        }
        match kept.standing(file, work) {
            Standing::Allowed(now) if grants_more(&now, known) => {
                (self.look_again)();
                Err(StartFailed::because("what you allowed it is read again: try again in a moment"))
            }
            Standing::Allowed(_) => Ok(kept.into_list_for(file)),
            standing => Err(StartFailed::of(StartError::NotAllowed(Box::new(standing)))),
        }
    }

    /// Starts `wanted` by `start`, the start of its contract's client, for `by` and waits until it serves, as long as
    /// `stopping` does not say to stop.
    pub(crate) fn start<P, F>(
        self: &Arc<Self>,
        wanted: Wanted<'_>,
        (by, stopping): (StartedBy, Stopping),
        start: impl FnOnce(&AllowList, &ModuleFile, &Starter) -> F + Send + 'static,
    ) -> Result<Running<P>, StartFailed>
    where
        P: Send + 'static,
        F: Future<Output = Result<P, StartError>> + Send + 'static,
    {
        if stopping() {
            return Err(StartFailed::Stopped);
        }
        let room = self.room(by)?;
        let list = self.allowing(wanted)?;
        sw_paths::make_private(&self.places.work()).map_err(StartFailed::of)?;
        let handle = self.handle().map_err(StartFailed::of)?;
        let (tell, stopped) = watch::channel(false);
        handle.spawn(watch_for_stop(stopping, tell));
        let (starter, file) = (self.starter(), wanted.file.clone());
        let asked = stopped.clone();
        let work = async move {
            let stop = async {
                until_stopped(asked).await;
                Err(StartFailed::Stopped)
            };
            let started = start(&list, &file, &starter);
            // dropped by the stop, the start ends what it began
            or(stop, async { started.await.map_err(StartFailed::of) }).await
        };
        let program = block_on(handle.spawn(work)).map_err(StartFailed::of)??;
        Ok(Running { program, stopped, _room: room, _host: Arc::clone(self) })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // dropped as usual a runtime waits for its threads, which a thread that serves calls must not
        if let Some(runtime) = locked(&self.runtime).take() {
            runtime.shutdown_background();
        }
    }
}

/// Whether `now` lets a program do anything that `known` does not.
fn grants_more(now: &Grants, known: &Grants) -> bool {
    // each by name, so that a new one is compared too
    let Grants { memory, temporary_files, gpu, network, unprotected } = *now;
    let is_new = [(gpu, known.gpu), (network, known.network), (unprotected, known.unprotected)];
    memory > known.memory || temporary_files > known.temporary_files || is_new.iter().any(|(now, known)| *now && !known)
}

/// Tells `tell` once `stopping` says to stop, as long as anybody listens.
async fn watch_for_stop(stopping: Stopping, tell: watch::Sender<bool>) {
    while !tell.is_closed() {
        if stopping() {
            tell.send_replace(true);
            return;
        }
        tokio::time::sleep(Duration::from(STOP_EVERY)).await;
    }
}

/// Ready once `stopped` says so. Where nobody can say it any more, as the runtime ended, it is ready too.
async fn until_stopped(mut stopped: watch::Receiver<bool>) {
    drop(stopped.wait_for(|is_asked| *is_asked).await);
}

/// Why the program called `label` did not start, as a person reads it.
pub fn not_started(label: &str, cause: &(dyn core::error::Error + Send + Sync + 'static)) -> String {
    let said = match cause.downcast_ref::<StartError>() {
        Some(StartError::Ended(ended) | StartError::Connect { ended, .. }) => ended.said.as_str(),
        _ => "",
    };
    told(label, &format!("not started: {}", with_causes(cause)), said)
}

/// `error` with its causes, each after a colon.
pub(crate) fn with_causes(error: &(dyn core::error::Error + 'static)) -> String {
    let causes = core::iter::successors(Some(error), |error| error.source());
    causes.map(ToString::to_string).collect::<Vec<_>>().join(": ")
}

#[cfg(test)]
mod tests {
    use super::{Grants, grants_more};
    use ww_si::Bytes;

    #[test]
    fn each_grant_more_is_seen_and_one_less_is_not() {
        let some = Grants {
            memory: Some(Bytes::new(2)),
            temporary_files: Some(Bytes::new(2)),
            gpu: true,
            network: true,
            unprotected: true,
        };
        let none = Grants::default();
        assert!(!grants_more(&some, &some));
        assert!(!grants_more(&none, &some));
        for less in [
            Grants { memory: Some(Bytes::new(1)), ..some },
            Grants { temporary_files: None, ..some },
            Grants { gpu: false, ..some },
            Grants { network: false, ..some },
            Grants { unprotected: false, ..some },
        ] {
            assert!(grants_more(&some, &less), "{less:?}");
        }
    }
}
