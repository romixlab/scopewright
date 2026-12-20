//! A sound card's capture stream recorded onto a run of its own through `eventfull_audio_record` (DEV-19).
//!
//! The stream blocks while it waits for a block, so a take runs on a thread of its own, never on the UI thread or in
//! a task. The samples stay as the device delivered them, in its container and valid bits; a block missing, an
//! overrun or a jump back is marked on the run, never filled or dropped unmarked. What the person must know while it
//! runs, each [NoticeOwned] a stream event gives, is kept for [SoundTake::notices] and told to the caller's [Tell].

use crate::locked;
use eventfull_audio_in::{Captured, NoticeOwned, RefusalOwned, SourceOwned};
use eventfull_audio_record::{Finished, RecordError, Recorder, RecorderOptions};
use eventfull_core::RunId;
use eventfull_store::Store;
use eventfull_time::ClockKey;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use sw_devices::SoundStream;
use ww_si::Millis;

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

/// A take that ended: its run closed in the store.
#[derive(Debug)]
pub struct Taken {
    /// The run and its map to the host clock, or why there is none.
    pub finished: Finished,
    /// The clock the run counts on, the device's: tick 0 at its first frame.
    pub clock: ClockKey,
}

/// What a take's thread does once the take ended, by a stop or by itself (a device unplugged): the caller places the
/// run, or tells why there is none.
pub type TakeDone = Box<dyn FnOnce(Result<Taken, SoundTakeError>) + Send>;

/// What a take's thread tells the caller of each notice as it comes: the endpoint's server keeps it for its clients.
pub type Tell = Box<dyn Fn(NoticeOwned) + Send>;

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
    /// [Self::stop] or the stream's end, telling each notice to `tell`; then `done` gets the run closed.
    ///
    /// # Errors
    ///
    /// [SoundTakeError::Record] when the recorder refuses the run, [SoundTakeError::Refused] when the device does not
    /// start, [SoundTakeError::Thread] without a thread: the run is closed then, holding what it has.
    pub fn begin(
        store: &Store,
        (mut stream, source): (SoundStream, &SourceOwned),
        options: RecorderOptions,
        (done, tell): (TakeDone, Tell),
    ) -> Result<Self, SoundTakeError> {
        let recorder = Recorder::begin(store, source, options)?;
        let run = recorder.run();
        if let Err(refusal) = stream.start() {
            closed(recorder);
            return Err(SoundTakeError::Refused(refusal));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let notices = Arc::new(Mutex::new(Vec::new()));
        let (asked, told) = (Arc::clone(&stop), Arc::clone(&notices));
        let mut held = Some((stream, recorder));
        let spawned = std::thread::Builder::new().name(THREAD.to_owned()).spawn({
            let (stream, recorder) = held.take().expect("held until the thread takes it");
            move || done(record((stream, recorder), &asked, (&told, &tell)))
        });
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

    /// Stops the device and waits until the take wrote what came before the stop and closed its run.
    ///
    /// # Errors
    ///
    /// [SoundTakeError::Panicked] when its thread panicked.
    pub fn stop(mut self) -> Result<(), SoundTakeError> {
        self.stop.store(true, Ordering::Release);
        let thread = self.thread.take().expect("joined only here");
        thread.join().map_err(|_| SoundTakeError::Panicked)
    }
}

impl Drop for SoundTake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Records `stream` until it is `asked` to stop and the device's last blocks came, keeping each notice in `told` and
/// telling it to `tell`.
fn record(
    (mut stream, mut recorder): (SoundStream, Recorder),
    asked: &AtomicBool,
    (told, tell): (&Mutex<Vec<NoticeOwned>>, &Tell),
) -> Result<Taken, SoundTakeError> {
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
        if recorder.stopped() {
            break Ok(());
        }
    };
    let clock = recorder.clock().key();
    let finished = recorder.finish();
    written?;
    Ok(Taken { finished: finished?, clock })
}

/// Waits for the next of `stream`'s blocks or events and writes it with `recorder`; a turn with none lets the recorder
/// look at the time. An event the person must know of is kept in `told` and told to `tell`.
fn turn(stream: &mut SoundStream, recorder: &mut Recorder, (told, tell): (&Mutex<Vec<NoticeOwned>>, &Tell)) -> Result<(), SoundTakeError> {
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
        logweaver_marks::warn!(
            name: "capture.sound_left_open",
            "a sound take that did not start left its run open: {error}",
            error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
        );
    }
}
