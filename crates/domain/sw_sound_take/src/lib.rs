//! A sound card's capture stream recorded onto a run of its own through `eventfull_audio_record` (DEV-19).
//!
//! The stream blocks while it waits for a block, so a take runs on a thread of its own, never on the UI thread or in
//! a task. The samples stay as the device delivered them, in its container and valid bits; a block missing, an
//! overrun or a jump back is marked on the run, never filled or dropped unmarked. What the person must know while it
//! runs, each [NoticeOwned] a stream event gives, is kept for [SoundTake::notices] and told to the caller, and so is
//! the take as it stands: its length, its size in the store and its marks ([TakeCalls]).
//!
//! The run counts on the device's clock from its first frame, and a device may take a while to deliver it. So the
//! caller hears twice where that frame stands: as the run begins, and once more as the first block comes.

mod gaps;

pub use gaps::{Gaps, Tally};

use eventfull_audio_in::{Captured, NoticeOwned, Rate, RefusalOwned, SourceOwned, TakeOwned};
use eventfull_audio_record::{Finished, RecordError, Recorder, RecorderOptions, TICKS_PER_SECOND};
use eventfull_core::RunId;
use eventfull_store::Store;
use eventfull_time::ClockKey;
use exact_units::Count;
use exact_units::units::{Frame, Item};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use sw_devices::SoundStream;
use ww_si::{Millis, Nanos};

/// `mutex` locked: the crate's one way to take a lock.
fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("a panic while a take's notices were held poisoned them")
}

/// How long a take waits for a block before it looks whether it was asked to stop.
const WAIT: Millis<u64> = Millis::new(20);

/// Most notices a take keeps; past it the oldest go. A stream that keeps losing blocks tells the same notice again.
pub const SOUND_NOTICES_MAX: usize = 64;

/// The name of a take's thread.
const THREAD: &str = "sw-sound-take";

/// A take could not start or did not end well.
#[derive(Debug)]
pub enum SoundTakeError {
    /// The recorder refused the run or the store failed while it wrote.
    Record(RecordError),
    /// The device refused to start or stop.
    Refused(RefusalOwned),
    /// No thread could be started for it: the platform has none.
    Thread(std::io::Error),
    /// Its thread panicked.
    Panicked,
}

impl core::fmt::Display for SoundTakeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Record(error) => write!(f, "the recording's run could not be written: {error}"),
            Self::Refused(refusal) => write!(f, "the device refused: {refusal}"),
            Self::Thread(error) => write!(f, "no thread for the recording: {error}"),
            Self::Panicked => f.write_str("the recording's thread panicked"),
        }
    }
}

impl std::error::Error for SoundTakeError {}

impl From<RecordError> for SoundTakeError {
    fn from(error: RecordError) -> Self {
        Self::Record(error)
    }
}

/// A take that ended, well or not: its run holds what came before the end.
#[derive(Debug)]
pub struct Taken {
    /// The run.
    pub run: RunId,
    /// The clock the run counts on, the device's: tick 0 at its first frame.
    pub clock: ClockKey,
    /// The run as it closed, with its map to the host clock or why there is none; `None` when the store failed to close
    /// it: it stays open there, as of a program that died.
    pub finished: Option<Finished>,
    /// Why the take ended early or its run did not close, the first failure of them.
    pub failed: Option<SoundTakeError>,
}

/// What a take's thread does once the take ended, by a stop, by itself (a device unplugged) or by a failure: the caller
/// places the run, also that of a take that failed, and tells the failure.
pub type TakeDone = Box<dyn FnOnce(Taken) + Send>;

/// Gets a take's recorder, which names its run, its tracks and the clock it counts on, and how long before the call
/// that clock's tick 0 was, the take's first frame.
pub type TakeStands = Box<dyn FnMut(&Recorder, Nanos<i64>) + Send>;

/// What a take's thread calls as the take goes on.
pub struct TakeCalls {
    /// Gets where the run stands, to place it while it records: as it begins, before the device starts, and once more
    /// as its first block comes.
    pub stands: TakeStands,
    /// Gets each notice as it comes: the endpoint's server keeps it for its clients.
    pub notice: Box<dyn Fn(NoticeOwned) + Send>,
    /// Gets the take as it stands: at its start, as it grows, at each mark, and closed, its whole size read.
    pub so_far: Box<dyn Fn(TakeOwned) + Send>,
    /// Gets the run, last.
    pub done: TakeDone,
}

/// A sound card's stream being recorded on a thread of its own, its samples as the device delivered them.
pub struct SoundTake {
    run: RunId,
    stop: Arc<AtomicBool>,
    notices: Arc<Mutex<Vec<NoticeOwned>>>,
    thread: Option<JoinHandle<()>>,
}

impl core::fmt::Debug for SoundTake {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SoundTake").field("run", &self.run).finish_non_exhaustive()
    }
}

impl SoundTake {
    /// Begins the run of `stream`, opened as `source` says, in `store`, starts the device and records it until
    /// [Self::stop] or the stream's end, telling `calls` what happens; at last its `done` gets the run closed.
    ///
    /// # Errors
    ///
    /// [SoundTakeError::Record] when the recorder refuses the run, [SoundTakeError::Refused] when the device does not
    /// start, [SoundTakeError::Thread] without a thread: the run is closed then, holding what it has.
    pub fn begin(
        store: &Arc<Store>,
        (mut stream, source): (SoundStream, &SourceOwned),
        options: RecorderOptions,
        mut calls: TakeCalls,
    ) -> Result<Self, SoundTakeError> {
        let recorder = Recorder::begin(store, source, options)?;
        let run = recorder.run();
        (calls.stands)(&recorder, Nanos::new(0));
        if let Err(refusal) = stream.start() {
            closed(recorder);
            return Err(SoundTakeError::Refused(refusal));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let notices = Arc::new(Mutex::new(Vec::new()));
        let (asked, told) = (Arc::clone(&stop), Arc::clone(&notices));
        let telling = Telling::new(Arc::clone(store), (calls.so_far, calls.stands), source.stream.format.rate);
        let (done, notice) = (calls.done, calls.notice);
        let spawned = std::thread::Builder::new()
            .name(THREAD.to_owned())
            .spawn(move || done(record((stream, recorder), &asked, (&told, &*notice), telling)));
        match spawned {
            Ok(thread) => Ok(Self { run, stop, notices, thread: Some(thread) }),
            Err(error) => Err(SoundTakeError::Thread(error)),
        }
    }

    /// The run.
    pub const fn run(&self) -> RunId {
        self.run
    }

    /// What the person must know of the take so far, oldest first.
    pub fn notices(&self) -> Vec<NoticeOwned> {
        locked(&self.notices).clone()
    }

    /// Asks the take to stop its device and does not wait: [Self::stop] does.
    pub fn ask_stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    /// Stops the device and waits until the take wrote what came before the stop and closed its run.
    ///
    /// # Errors
    ///
    /// [SoundTakeError::Panicked] when its thread panicked.
    pub fn stop(mut self) -> Result<(), SoundTakeError> {
        self.ask_stop();
        let thread = self.thread.take().expect("joined only here");
        thread.join().map_err(|_| SoundTakeError::Panicked)
    }
}

impl Drop for SoundTake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Tells the caller how a take stands, its size read from the store it is written to.
struct Telling {
    store: Arc<Store>,
    so_far: Box<dyn Fn(TakeOwned) + Send>,
    /// Gets where the run stands as its first block comes; `None` once it did.
    stands: Option<TakeStands>,
    /// The frames the device delivers a second.
    rate: Rate,
    /// What the take grows by between two reads of its size, half a second of frames; a new mark is told at once.
    every: Count<Frame, u64>,
    /// The length its size is read at next.
    due: Count<Frame, u64>,
    /// Its marks as last told, those that went counted.
    marks: Count<Item, u64>,
    /// Whether its size reads: after a failure it is not asked again, the recording goes on.
    reads: bool,
}

impl Telling {
    fn new(store: Arc<Store>, (so_far, stands): (Box<dyn Fn(TakeOwned) + Send>, TakeStands), rate: Rate) -> Self {
        Self {
            store,
            so_far,
            stands: Some(stands),
            rate,
            every: Count::new(u64::from((rate / 2).get())),
            due: Count::new(0),
            marks: Count::new(0),
            reads: true,
        }
    }

    /// Tells the take of `recorder` when it has a new mark or grew by [Self::every], and where its run stands as its
    /// first frames came.
    fn tell(&mut self, recorder: &mut Recorder) {
        let take = recorder.so_far();
        if take.length.get() > 0
            && let Some(mut stands) = self.stands.take()
        {
            stands(recorder, lasts(take.length, self.rate));
        }
        let marks = Count::new((take.marks.len() as u64).saturating_add(take.marks_dropped.get()));
        let grown = take.length >= self.due;
        if !grown && marks == self.marks {
            return;
        }
        self.marks = marks;
        if grown {
            self.due = Count::new(take.length.get().saturating_add(self.every.get()).max(1));
            let read = self.reads.then(|| recorder.measure(&self.store));
            self.read(read);
        }
        (self.so_far)(recorder.so_far().clone());
    }

    /// Tells the take as `finished` closed it.
    fn closed(&mut self, finished: &mut Finished) {
        let read = self.reads.then(|| finished.measure(&self.store));
        self.read(read);
        (self.so_far)(finished.take.clone());
    }

    /// Takes what a `read` of the size came to; a failure is logged once.
    fn read(&mut self, read: Option<Result<(), RecordError>>) {
        if let Some(Err(error)) = read {
            self.reads = false;
            logweaver_marks::warn!(
                name: "capture.sound_size_unread",
                "the size of a sound take cannot be read: {error}",
                error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
            );
        }
    }
}

/// How long `frames` last at `rate`, rounded down as the recorder's ticks are, 1 ns each.
fn lasts(frames: Count<Frame, u64>, rate: Rate) -> Nanos<i64> {
    let ticks = u128::from(frames.get()) * u128::from(TICKS_PER_SECOND) / u128::from(rate.get()).max(1);
    // 292 years of sound pass i64 nanoseconds
    Nanos::new(i64::try_from(ticks).unwrap_or(i64::MAX))
}

/// Records `stream` until it is `asked` to stop and the device's last blocks came, keeping each notice in `told`,
/// telling it to `tell` and the take as it stands to `telling`.
fn record(
    (mut stream, mut recorder): (SoundStream, Recorder),
    asked: &AtomicBool,
    (told, tell): (&Mutex<Vec<NoticeOwned>>, &dyn Fn(NoticeOwned)),
    mut telling: Telling,
) -> Taken {
    let mut stopping = false;
    let written = loop {
        if !stopping && asked.load(Ordering::Acquire) {
            stopping = true;
            if let Err(refusal) = stream.stop() {
                break Err(SoundTakeError::Refused(refusal));
            }
        }
        if let Err(error) = turn(&mut stream, &mut recorder, (told, tell)) {
            break Err(error);
        }
        telling.tell(&mut recorder);
        if recorder.stopped() {
            break Ok(());
        }
    };
    let (run, clock) = (recorder.run(), recorder.clock().key());
    let (finished, unclosed) = match recorder.finish() {
        Ok(mut finished) => {
            telling.closed(&mut finished);
            (Some(finished), None)
        }
        Err(error) => {
            left_open(&error);
            (None, Some(SoundTakeError::Record(error)))
        }
    };
    Taken { run, clock, finished, failed: written.err().or(unclosed) }
}

/// Waits for the next of `stream`'s blocks or events and writes it with `recorder`; a turn with none lets the recorder
/// look at the time. An event the person must know of is kept in `told` and told to `tell`.
fn turn(
    stream: &mut SoundStream,
    recorder: &mut Recorder,
    (told, tell): (&Mutex<Vec<NoticeOwned>>, &dyn Fn(NoticeOwned)),
) -> Result<(), SoundTakeError> {
    let next = stream.next(Duration::from_millis(WAIT.get())).map_err(SoundTakeError::Refused)?;
    let Some(captured) = next else {
        return recorder.idle().map_err(SoundTakeError::Record);
    };
    if let Captured::Event(event) = &captured
        && let Some(notice) = NoticeOwned::of_event(event)
    {
        tell(notice.clone());
        keep(told, notice);
    }
    recorder.take(&captured).map_err(SoundTakeError::Record)
}

/// Keeps `notice` in `told`, the oldest going past [SOUND_NOTICES_MAX].
fn keep(told: &Mutex<Vec<NoticeOwned>>, notice: NoticeOwned) {
    let mut notices = locked(told);
    if notices.len() >= SOUND_NOTICES_MAX {
        notices.remove(0);
    }
    notices.push(notice);
}

/// Closes the run of a take that did not start; a store that fails then keeps it open, as of a program that died.
fn closed(recorder: Recorder) {
    if let Err(error) = recorder.finish() {
        left_open(&error);
    }
}

/// The store did not close the run of a take because of `error`.
fn left_open(error: &RecordError) {
    logweaver_marks::warn!(
        name: "capture.sound_left_open",
        "a sound take left its run open: {error}",
        error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
    );
}
