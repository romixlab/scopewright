//! Waiting for a module without trusting it: whoever waits can stop, and a silence has an end (DATA-15).

#[cfg(not(target_arch = "wasm32"))]
use super::own::Own;
use core::future::Future;
use core::ops::{ControlFlow, Deref};
use core::task::{Context, Poll};
use eventfull_reader_api::ReaderModuleDyn;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Wake, Waker};
use sw_modules::{ReaderModule, StartError, StartedBy};
use ww_si::Millis;

/// Why it was waited no more. What was waited for is dropped then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ended {
    /// It was stopped.
    Stopped,
    /// Nothing came for so long.
    Silent(Millis<u32>),
}

/// Asked again and again while something is waited for.
pub(crate) type Go<'a> = &'a dyn Fn() -> ControlFlow<()>;

/// The patience with a start that the person can stop: 49 days.
pub(crate) const NO_LIMIT: Millis<u32> = Millis::new(u32::MAX);

/// A module of readers that [start] started.
type Module = Box<dyn ReaderModuleDyn>;

/// A module of readers that runs, for one piece of work. Dropped, it ends.
pub(crate) enum Started {
    /// The app's own in the worker's process.
    #[cfg(not(target_arch = "wasm32"))]
    Own(Box<Own>),
    /// Any other: a program of the person's, or one in place.
    Module(Module),
}

impl Deref for Started {
    type Target = dyn ReaderModuleDyn;

    fn deref(&self) -> &Self::Target {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Own(own) => &**own,
            Self::Module(module) => &**module,
        }
    }
}

/// The app's own readers at work, where a feed is attached to them. Dropped, they end.
pub(crate) enum OwnReaders {
    /// In the worker's process.
    #[cfg(not(target_arch = "wasm32"))]
    Program(Box<Own>),
    /// In this one.
    Here(Box<eventfull_reader_module::Module>),
}

impl Deref for OwnReaders {
    type Target = dyn ReaderModuleDyn;

    fn deref(&self) -> &Self::Target {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Program(own) => &**own,
            Self::Here(module) => &**module,
        }
    }
}

pub(crate) use clock::{Clock, Whole};

#[cfg(not(target_arch = "wasm32"))]
mod clock {
    use super::super::lane::TICK;
    use super::{Arc, Ended, Wake};
    use core::cell::Cell;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::thread::Thread;
    use std::time::{Duration, Instant};
    use ww_si::Millis;

    /// Wakes the thread that waits.
    pub(super) struct Bell(Thread);

    impl Bell {
        pub(super) fn new() -> Self {
            Self(std::thread::current())
        }
    }

    impl Wake for Bell {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    /// Where the time comes from: the system, or a test.
    #[derive(Clone, Default)]
    pub(crate) struct Clock(Option<Arc<dyn Fn() -> Instant + Send + Sync>>);

    impl Clock {
        #[cfg(feature = "test-support")]
        pub(crate) fn by(now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
            Self(Some(Arc::new(now)))
        }

        fn now(&self) -> Instant {
            self.0.as_ref().map_or_else(Instant::now, |now| now())
        }
    }

    /// The time a piece of work may take in all, however often it answers. It is looked at many times a second: a longer gap
    /// is an app that was asleep, and counts for one second at most.
    pub(crate) struct Whole {
        clock: Clock,
        so_far: Cell<Duration>,
        last: Cell<Instant>,
        max: Millis<u32>,
    }

    impl Whole {
        /// From now on.
        pub(crate) fn new(max: Millis<u32>, clock: &Clock) -> Self {
            Self {
                clock: clock.clone(),
                so_far: Cell::new(Duration::ZERO),
                last: Cell::new(clock.now()),
                max,
            }
        }

        /// The work got further: all of the time is there again.
        pub(crate) fn again(&self) {
            self.so_far.set(Duration::ZERO);
            self.last.set(self.clock.now());
        }

        /// Whether the time is over.
        pub(crate) fn is_over(&self) -> bool {
            const GAP_MAX: Duration = Duration::from_secs(1);
            let now = self.clock.now();
            let gap = now.duration_since(self.last.replace(now)).min(GAP_MAX);
            self.so_far.set(self.so_far.get().saturating_add(gap));
            self.so_far.get() >= Duration::from(self.max)
        }
    }

    /// How long nothing came. A sum of waits, so an app that was busy or asleep counts for nothing.
    pub(super) struct Silence {
        so_far: Duration,
        patience: Millis<u32>,
    }

    impl Silence {
        pub(super) fn new(patience: Millis<u32>) -> Self {
            Self { so_far: Duration::ZERO, patience }
        }

        /// Counts one wait that began at `start`.
        fn add(&mut self, start: Instant) -> Result<(), Ended> {
            self.so_far += start.elapsed().min(Duration::from(TICK));
            if self.so_far >= Duration::from(self.patience) {
                Err(Ended::Silent(self.patience))
            } else {
                Ok(())
            }
        }

        /// Waits a moment, or until the bell of this thread rings.
        pub(super) fn wait(&mut self, _: &Bell) -> Result<(), Ended> {
            let start = Instant::now();
            std::thread::park_timeout(Duration::from(TICK));
            self.add(start)
        }

        /// What comes from `from` within a moment; the outer error where nothing can come any more.
        pub(super) fn receive<T>(&mut self, from: &Receiver<T>) -> Result<Result<Option<T>, Ended>, RecvTimeoutError> {
            let start = Instant::now();
            match from.recv_timeout(Duration::from(TICK)) {
                Ok(came) => Ok(Ok(Some(came))),
                Err(RecvTimeoutError::Timeout) => Ok(self.add(start).map(|()| None)),
                Err(gone @ RecvTimeoutError::Disconnected) => Err(gone),
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod clock {
    use super::{Arc, Ended, Wake};
    use core::sync::atomic::{AtomicBool, Ordering};
    use ww_si::Millis;

    /// Notes that something may have come. There is one thread, so nothing comes while it waits.
    pub(super) struct Bell(AtomicBool);

    impl Bell {
        pub(super) fn new() -> Self {
            Self(AtomicBool::new(false))
        }
    }

    impl Wake for Bell {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    /// The web has none here.
    #[derive(Clone, Default)]
    pub(crate) struct Clock;

    /// Never over: there is no clock, and nothing that would wait.
    pub(crate) struct Whole;

    impl Whole {
        pub(crate) fn new(_: Millis<u32>, _: &Clock) -> Self {
            Self
        }

        #[expect(clippy::unused_self, reason = "elsewhere it has a clock")]
        pub(crate) fn again(&self) {}

        #[expect(clippy::unused_self, reason = "elsewhere it has a clock")]
        pub(crate) fn is_over(&self) -> bool {
            false
        }
    }

    /// Nothing can be waited for: what is not there at once never comes.
    pub(super) struct Silence(Millis<u32>);

    impl Silence {
        pub(super) fn new(patience: Millis<u32>) -> Self {
            Self(patience)
        }

        pub(super) fn wait(&mut self, bell: &Bell) -> Result<(), Ended> {
            if bell.0.swap(false, Ordering::Relaxed) {
                Ok(())
            } else {
                Err(Ended::Silent(self.0))
            }
        }
    }
}

/// What `work` gives. `go` is asked many times a second.
///
/// # Errors
///
/// [Ended] when `go` stopped it, or when nothing came within `patience`.
pub(crate) fn wait_for<T>(work: impl Future<Output = T>, patience: Millis<u32>, go: Go<'_>) -> Result<T, Ended> {
    let mut work = pin!(work);
    let bell = Arc::new(clock::Bell::new());
    let waker = Waker::from(Arc::clone(&bell));
    let mut silence = clock::Silence::new(patience);
    loop {
        if go().is_break() {
            return Err(Ended::Stopped);
        }
        if let Poll::Ready(given) = work.as_mut().poll(&mut Context::from_waker(&waker)) {
            return Ok(given);
        }
        silence.wait(&bell)?;
    }
}

/// Starts `module` for `by`. `go` is asked many times a second. A start may wait until other programs end: where the person
/// can stop it, `patience` is [NO_LIMIT].
///
/// It runs on a thread of its own: one that never comes back holds up nothing, and what it starts too late ends at once.
///
/// # Errors
///
/// [Ended], and inside why it did not start.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start(module: &ReaderModule, by: StartedBy, patience: Millis<u32>, go: Go<'_>) -> Result<Result<Module, StartError>, Ended> {
    use core::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::sync_channel;

    let is_stopped = Arc::new(AtomicBool::new(false));
    let (give, from) = sync_channel(1);
    let (module, stopped) = (module.clone(), Arc::clone(&is_stopped));
    let starts = move || {
        // nobody may wait any more: then it is dropped here, which ends it
        drop(give.send(module.start_for(by, Arc::new(move || stopped.load(Ordering::Relaxed)))));
    };
    if let Err(error) = std::thread::Builder::new().name("reader-start".to_owned()).spawn(starts) {
        return Ok(Err(error.into()));
    }
    let mut silence = clock::Silence::new(patience);
    let ended = loop {
        if go().is_break() {
            break Ended::Stopped;
        }
        match silence.receive(&from) {
            Ok(Ok(Some(started))) => return Ok(started),
            Ok(Ok(None)) => {}
            Ok(Err(ended)) => break ended,
            Err(_) => return Ok(Err("its start failed".into())),
        }
    };
    is_stopped.store(true, Ordering::Relaxed);
    Err(ended)
}

/// Starts `module` for `by`, in place.
///
/// # Errors
///
/// Inside, why it did not start.
#[cfg(target_arch = "wasm32")]
pub(crate) fn start(module: &ReaderModule, by: StartedBy, _: Millis<u32>, _: Go<'_>) -> Result<Result<Module, StartError>, Ended> {
    Ok(module.start_for(by, Arc::new(|| false)))
}
