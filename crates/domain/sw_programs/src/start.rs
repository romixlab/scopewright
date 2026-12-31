//! The start of a program for one piece of work, and how many may run at once.

use crate::agreed::{Agreed, Signed};
use crate::places::{Places, read_list, read_switched};
use crate::signed::{SignedFiles, Trust};
use crate::withdrawals::Withdrawals;
use crate::words::withdrawn_since;
use crate::{Work, told};
use core::time::Duration;
use eventfull_call_host::Caller;
use eventfull_module_host::{AllowList, Grants, ModuleFile, Relay, Standing, StartError, Starter, closes_files};
use futures_lite::future::{block_on, or};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Instant;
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
/// Time between two looks at whether a program that runs was withdrawn, also by a list that another Scopewright got.
const WITHDRAWN_EVERY: Millis<u64> = Millis::new(1000);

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
    /// The program, what it holds, and whether it is to stop: for a job that ends the program itself. Drop the second after
    /// the first.
    pub(crate) fn split(self) -> (P, Held, Stopping) {
        let Self { program, stopped, _room: room, _host: host } = self;
        (program, Held { _room: room, _host: host }, Arc::new(move || *stopped.borrow()))
    }

    /// The program, through its contract's client.
    pub const fn program(&self) -> &P {
        &self.program
    }

    /// Ready once what it was started for is to stop, or once Scopewright withdrew the program.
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
    /// Which programs Scopewright withdrew.
    pub(crate) withdrawals: Arc<Withdrawals>,
    /// The runtime the links run on, made for the first program.
    runtime: Mutex<Option<Runtime>>,
    /// One permit for each program that runs.
    room: Arc<Semaphore>,
    /// One permit for each of them that no person started.
    room_of_others: Arc<Semaphore>,
    /// Makes the calls of menu entries: the one of the app, so that one call of a module runs at a time (DATA-26).
    pub(crate) caller: Caller,
    /// Looks for the programs and the list again, in the background.
    look_again: Box<dyn Fn() + Send + Sync>,
}

/// How a program is started: through `relay`, in a folder of its own in `places`.
fn starter(relay: &Relay, places: &Places) -> Starter {
    Starter {
        relay: relay.clone(),
        work: places.work(),
        memory_default: MEMORY_DEFAULT,
        memory_max: MEMORY_MAX,
        start_max: Starter::START_MAX,
    }
}

/// The place of a program that runs, free again once dropped.
pub(crate) struct Room {
    _of_all: OwnedSemaphorePermit,
    _of_others: Option<OwnedSemaphorePermit>,
}

/// What [Host::ground] makes ready for one program.
pub(crate) struct Ground {
    /// Its place among those that run, kept until it ended.
    pub(crate) room: Room,
    /// The list of allowed programs that it starts by.
    pub(crate) list: AllowList,
    /// Where its link runs.
    pub(crate) handle: Handle,
    /// Told once it is to stop.
    pub(crate) stopped: watch::Receiver<bool>,
}

impl Host {
    pub(crate) fn new(
        process: Process,
        (relay, places): (Relay, Places),
        (trust, withdrawals): (Trust, Withdrawals),
        look_again: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            caller: Caller::new(starter(&relay, &places)),
            process,
            places,
            relay,
            trust,
            withdrawals: Arc::new(withdrawals),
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

    /// The list of allowed programs as it is on the disk now, where it or the signature beside `wanted` still allows that. The
    /// person may have taken it back or turned it off since the look, the signature may be gone, or another Scopewright of theirs
    /// may have allowed more, which nobody here was asked about. Nothing where Scopewright withdrew the program and the person did
    /// not allow it since.
    fn allowing(&self, wanted: Wanted<'_>) -> Result<AllowList, StartFailed> {
        let Wanted { file, known, work } = wanted;
        let barred = self.withdrawals.barred();
        if let Some(withdrawn) = barred.of(&file.hash).filter(|withdrawn| !withdrawn.is_allowed) {
            (self.look_again)();
            return Err(StartFailed::because(withdrawn_since(&withdrawn.what)));
        }
        let mut kept = Agreed::of(read_list(&self.places).map_err(StartFailed::because)?.list).with_barred(barred);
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

    /// All that a program needs before it starts for `by`: a place, the person's permission as it is now, and who tells it to
    /// stop.
    pub(crate) fn ground(&self, wanted: Wanted<'_>, (by, stopping): (StartedBy, Stopping)) -> Result<Ground, StartFailed> {
        if stopping() {
            return Err(StartFailed::Stopped);
        }
        let room = self.room(by)?;
        let list = self.allowing(wanted)?;
        sw_paths::make_private(&self.places.work()).map_err(StartFailed::of)?;
        let handle = self.handle().map_err(StartFailed::of)?;
        let (tell, stopped) = watch::channel(false);
        let (withdrawals, hash) = (Arc::clone(&self.withdrawals), wanted.file.hash);
        handle.spawn(watch_for_stop(stopping, move || withdrawals.bars(&hash), tell));
        Ok(Ground { room, list, handle, stopped })
    }

    /// Starts `wanted` by `start`, the start of its contract's client, for `by` and waits until it serves, as long as
    /// `stopping` does not say to stop.
    pub(crate) fn start<P, F>(
        self: &Arc<Self>,
        wanted: Wanted<'_>,
        asked: (StartedBy, Stopping),
        start: impl FnOnce(&AllowList, &ModuleFile, &Starter) -> F + Send + 'static,
    ) -> Result<Running<P>, StartFailed>
    where
        P: Send + 'static,
        F: Future<Output = Result<P, StartError>> + Send + 'static,
    {
        let Ground { room, list, handle, stopped } = self.ground(wanted, asked)?;
        let (starter, file) = (starter(&self.relay, &self.places), wanted.file.clone());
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
    let Grants { memory, temporary_files, gpu, network, openers, unprotected } = now;
    let is_new = [(*gpu, known.gpu), (*network, known.network), (*unprotected, known.unprotected)];
    *memory > known.memory
        || *temporary_files > known.temporary_files
        || !openers.is_subset(&known.openers)
        || is_new.iter().any(|(now, known)| *now && !known)
}

/// Tells `tell` once `stopping` says to stop or `is_barred` that the program must not run, as long as anybody listens.
async fn watch_for_stop(stopping: Stopping, is_barred: impl Fn() -> bool + Send, tell: watch::Sender<bool>) {
    let mut look_at = Instant::now();
    while !tell.is_closed() {
        let is_due = Instant::now() >= look_at;
        if stopping() || (is_due && is_barred()) {
            tell.send_replace(true);
            return;
        }
        if is_due {
            look_at = Instant::now() + Duration::from(WITHDRAWN_EVERY);
        }
        tokio::time::sleep(Duration::from(STOP_EVERY)).await;
    }
}

/// Ready once `stopped` says so. Where nobody can say it any more, as the runtime ended, it is ready too.
pub(crate) async fn until_stopped(mut stopped: watch::Receiver<bool>) {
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
    use super::{Grants, grants_more, watch_for_stop};
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::runtime::Builder;
    use tokio::sync::watch;
    use ww_si::Bytes;

    /// The looks at whether a program is withdrawn until it is told to stop, where the first `fine` of them find that it is not.
    fn looks_until_stopped(fine: usize) -> usize {
        let looks = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&looks);
        let is_barred = move || counted.fetch_add(1, Ordering::Relaxed) >= fine;
        let (tell, stopped) = watch::channel(false);
        let runtime = Builder::new_current_thread().enable_time().build().expect("a runtime");
        runtime.block_on(watch_for_stop(Arc::new(|| false), is_barred, tell));
        assert!(*stopped.borrow(), "it is told");
        looks.load(Ordering::Relaxed)
    }

    #[test]
    fn a_program_ends_with_the_first_look_that_finds_it_withdrawn_and_not_before() {
        assert_eq!([0, 1].map(looks_until_stopped), [1, 2]);
    }

    #[test]
    fn each_grant_more_is_seen_and_one_less_is_not() {
        let some = Grants {
            memory: Some(Bytes::new(2)),
            temporary_files: Some(Bytes::new(2)),
            gpu: true,
            network: true,
            openers: ["a card".to_owned()].into(),
            unprotected: true,
        };
        let none = Grants::default();
        assert!(!grants_more(&some, &some));
        assert!(!grants_more(&none, &some));
        for less in [
            Grants { memory: Some(Bytes::new(1)), ..some.clone() },
            Grants { temporary_files: None, ..some.clone() },
            Grants { gpu: false, ..some.clone() },
            Grants { network: false, ..some.clone() },
            Grants { openers: BTreeSet::new(), ..some.clone() },
            Grants { unprotected: false, ..some.clone() },
        ] {
            assert!(grants_more(&some, &less), "{less:?}");
        }
    }
}
