//! The recordings of a file taken in, such as a sound, by the app's own readers (DATA-15).
//!
//! Their samples come over a feed beside the calls, straight into a [RecordingSink] of the app. The readers run in the
//! worker's process, or in place where there is none.

use super::error::{FileChange, ImportError};
use super::file::{Asked, FileBytes, version};
use super::importer::Importer;
use super::job::Progress;
use super::module_error::{ModuleFault, ended as ended_by, module_error, run_error};
use super::opened::{Looked, ReadAs};
use super::read::{Work, find};
use super::wait::{Ended, NO_LIMIT, OwnReaders, Whole, wait_for};
use core::cell::Cell;
use core::ops::ControlFlow;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use core::task::{Context, Poll};
use eventfull_feed::{EventRef, FeedSample, LevelsBatch, RunsError, WriteItems};
use eventfull_feed_api::{Gap, HowOwned, Late, Limits, RunId};
use eventfull_reader_api::{
    BeginError, FoundOwned, JobEnd, ReaderInfoOwned, RecordingOwned, RecordingSink, RestOwned, WantedOwned, WantedRecordingOwned,
};
use eventfull_table_host::{FeedLink, Opening, RowSink};
use eventfull_time::Tick;
use std::sync::Arc;
use sw_import_csv::RowCount;
use sw_modules::ReaderModule;
use wire_weaver::CallContext;
use ww_si::Bytes;
#[cfg(not(target_arch = "wasm32"))]
use ww_si::Millis;
use ww_tape::{DescribeOwned, ItemNum, SeriesGrid, TrackNum};

/// How long the writer of a job that was given up may take to let go of its run.
#[cfg(not(target_arch = "wasm32"))]
const LET_GO_MAX: Millis<u32> = Millis::new(10_000);

/// What is taken in of a file: what a [look](Importer::look) saw, and how it read the file.
#[derive(Debug, Clone, Copy)]
pub struct Recorded<'a> {
    /// How the file was read, and is read again.
    pub read_as: &'a ReadAs,
    /// What it held. All of its recordings are taken in, and none of its tables.
    pub looked: &'a Looked,
}

impl Importer {
    /// Takes every recording of `file` in, as [seen](Recorded) in a look, into `sink`. What only the reading could show comes
    /// back. `file` has to be what it was then, also at the end.
    ///
    /// `sink` is told of every end, also of a stop. After an error that comes behind that end, such as a file that changed
    /// meanwhile, it was told that all came: whoever shows what came does so only after this gave no error.
    ///
    /// `go` is told the progress many times a second, also while the readers are silent; [ControlFlow::Break] stops it and
    /// ends them. The time in which the sink writes counts against no reader.
    ///
    /// It waits for the file, the readers and the sink: call it on a thread of its own.
    ///
    /// # Errors
    ///
    /// As [read](Self::read). [ImportError::Module] also for the reader of another module than the app's own.
    pub fn read_recordings<S: RecordingSink>(
        &self,
        in_use: &[ReaderModule],
        file: &mut dyn FileBytes,
        recorded: Recorded<'_>,
        sink: &mut S,
        go: &dyn Fn(Progress) -> ControlFlow<()>,
    ) -> Result<RestOwned, ImportError> {
        let (listed, info) = due(in_use, file, recorded)?;
        let (given, of) = (Cell::new(Bytes::new(0)), file.size());
        let told = || go(Progress { read: given.get().min(of), of, rows: RowCount::new(0) });
        let readers = self.open_own(listed, &told)?;
        let cx = CallContext::local();
        let work = Work {
            listed,
            info,
            module: &*readers,
            cx: &cx,
            patience: self.patience,
            go: &told,
            done: &Cell::new(None),
        };
        let mut asked = Asked { file, given: &given };
        let (opening, found) = work.begin(&mut asked, recorded.read_as)?;
        if found != recorded.looked.found {
            return Err(module_error(listed, ModuleFault::OtherParts));
        }
        let still = Whole::new(self.patience, &self.clock);
        let rest = pour(&work, (&readers, opening), &mut asked, (sink, &found), &still)?;
        asked.file.unchanged().map_err(ImportError::Source)?;
        Ok(rest)
    }
}

/// The reader that is to take `file` in as [seen](Recorded), and its module.
///
/// # Errors
///
/// It is not one of the app's own, or the file changed since the look.
pub(super) fn due<'a>(
    in_use: &'a [ReaderModule],
    file: &dyn FileBytes,
    recorded: Recorded<'_>,
) -> Result<(&'a ReaderModule, &'a ReaderInfoOwned), ImportError> {
    let (listed, info) = find(in_use, &recorded.read_as.reader)?;
    if listed.is_program {
        let why = "recordings are taken in by the readers of the app alone".to_owned();
        return Err(module_error(listed, ModuleFault::Asked(why)));
    }
    if version(file) != recorded.looked.version {
        return Err(ImportError::Changed(FileChange::SinceLook));
    }
    Ok((listed, info))
}

/// Reads every recording of what was `found` into `sink`. It takes as long as it gets further: `still` runs only while
/// nothing does.
fn pour<S: RecordingSink>(
    work: &Work<'_>,
    (readers, opening): (&OwnReaders, Opening<'_>),
    asked: &mut Asked<'_>,
    (sink, found): (&mut S, &FoundOwned),
    still: &Whole,
) -> Result<RestOwned, ImportError> {
    let given = asked.given;
    let writes = Arc::new(Writes::default());
    let mut told = Told::new(sink, Arc::clone(&writes));
    let (last, is_silent) = (Cell::new((Bytes::new(0), 0)), Cell::new(false));
    let goes = || {
        let now = (given.get(), writes.count.load(Ordering::Relaxed));
        if last.replace(now) != now || writes.is_busy.load(Ordering::Relaxed) {
            still.again();
        }
        is_silent.set(still.is_over());
        if is_silent.get() { ControlFlow::Break(()) } else { (work.go)() }
    };
    #[cfg(not(target_arch = "wasm32"))]
    let _on_it = match readers {
        OwnReaders::Program(own) => Some(own.enter()),
        OwnReaders::Here(_) => None,
    };
    let link = link_to(readers);
    let read = async {
        let reading = opening.feed_link(&link).read(all_recordings(found)).await?;
        reading.run(asked, &mut NoRows, &mut told, &|_| ControlFlow::Continue(())).await
    };
    let ended = wait_for(read, NO_LIMIT, &goes);
    if ended.is_err() {
        told.given_up();
    }
    ended
        .map_err(|why| match why {
            Ended::Stopped if is_silent.get() => module_error(work.listed, ModuleFault::Hangs { after: work.patience }),
            why => ended_by(work.listed, why),
        })?
        .map_err(|error| run_error(work.listed, error))
}

/// The most bytes of one definition of a track: that of a bank names each of its signals. No message is longer either.
const DEFINITION_MAX: Bytes<u32> = Bytes::new(4 << 20);

/// The feed of `readers`, one for as long as they live.
///
/// That of the readers in place has no timer: where the app has threads, the one that waits looks at the stop by itself many
/// times a second, also while the disk is stuck.
pub(super) fn link_to(readers: &OwnReaders) -> FeedLink<'_> {
    let link = match readers {
        #[cfg(not(target_arch = "wasm32"))]
        OwnReaders::Program(own) => FeedLink::new(Arc::new(eventfull_module_host::TokioTimer::start()), move |request| async move {
            own.program().attach(&CallContext::local(), request).await
        }),
        OwnReaders::Here(module) => FeedLink::in_app(|request, carrier| module.attach(request, carrier)),
    };
    link.with_limits(Limits { definition: DEFINITION_MAX, ..Limits::DEFAULT })
}

/// Every track of every recording that was `found`, and no table.
pub(super) fn all_recordings(found: &FoundOwned) -> WantedOwned {
    let recordings = (0_u16..).zip(&found.recordings).map(|(recording, said)| WantedRecordingOwned {
        recording,
        tracks: said.tracks.iter().map(|track| track.def.number).collect(),
    });
    WantedOwned { recordings: recordings.collect(), ..WantedOwned::default() }
}

/// No table is asked for, so none comes.
pub(super) struct NoRows;

impl RowSink for NoRows {
    fn block(&mut self, _: eventfull_table_api::BlockOwned) -> Result<(), eventfull_table_host::OwnError> {
        Err("rows came that nobody asked for".into())
    }
}

/// What the writer of a recording does, as the one who waits sees it.
#[derive(Default)]
pub(super) struct Writes {
    /// The calls it had.
    count: AtomicU64,
    /// It is in one of them, or waits for the store.
    is_busy: AtomicBool,
}

/// The app's sink, which sees whether its writers get further.
pub(super) struct Told<'s, S> {
    sink: &'s mut S,
    writes: Arc<Writes>,
    /// It was told how the job ended.
    is_over: bool,
}

impl<'s, S: RecordingSink> Told<'s, S> {
    pub(super) fn new(sink: &'s mut S, writes: Arc<Writes>) -> Self {
        Self { sink, writes, is_over: false }
    }

    /// Tells the sink of a job that was dropped, once its writer let go of the run.
    fn given_up(&mut self) {
        if core::mem::replace(&mut self.is_over, true) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let started = std::time::Instant::now();
            // each writer holds one
            while Arc::strong_count(&self.writes) > 2 && started.elapsed() < LET_GO_MAX.into() {
                std::thread::sleep(super::lane::TICK.into());
            }
        }
        // what stays is taken back when the project is opened again
        drop(self.sink.close(JobEnd::Cancelled));
    }
}

impl<S: RecordingSink> RecordingSink for Told<'_, S> {
    type Writer = Watched<S::Writer>;

    fn begin(&mut self, recording: &RecordingOwned, tracks: &[TrackNum]) -> Result<(RunId, Self::Writer), BeginError> {
        let (run, writer) = self.sink.begin(recording, tracks)?;
        Ok((run, Watched { writer, writes: Arc::clone(&self.writes) }))
    }

    fn end(&mut self, writer: Self::Writer, how: &HowOwned) -> Result<(), RunsError> {
        self.sink.end(writer.writer, how)
    }

    fn close(&mut self, over: JobEnd<'_>) -> Result<(), RunsError> {
        self.is_over = true;
        self.sink.close(over)
    }
}

/// A writer that tells when it works.
pub(super) struct Watched<W> {
    // dropped first: who waits for `writes` finds the run let go
    writer: W,
    writes: Arc<Writes>,
}

impl<W: WriteItems> Watched<W> {
    fn does<T>(&mut self, write: impl FnOnce(&mut W) -> Result<T, W::Error>) -> Result<T, W::Error> {
        self.writes.is_busy.store(true, Ordering::Relaxed);
        let done = write(&mut self.writer);
        self.writes.count.fetch_add(1, Ordering::Relaxed);
        self.writes.is_busy.store(false, Ordering::Relaxed);
        done
    }
}

impl<W: WriteItems> WriteItems for Watched<W> {
    type Error = W::Error;

    fn poll_room(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), W::Error>> {
        let room = self.writer.poll_room(cx);
        self.writes.is_busy.store(room.is_pending(), Ordering::Relaxed);
        room
    }

    fn define(&mut self, definition: &DescribeOwned) -> Result<(), W::Error> {
        self.does(|writer| writer.define(definition))
    }

    fn restart(&mut self, track: TrackNum) -> Result<(), W::Error> {
        self.does(|writer| writer.restart(track))
    }

    fn begin_track(&mut self, track: TrackNum, first_item: ItemNum) -> Result<ItemNum, W::Error> {
        self.does(|writer| writer.begin_track(track, first_item))
    }

    fn push(&mut self, track: TrackNum, item: EventRef<'_>) -> Result<(), W::Error> {
        self.does(|writer| writer.push(track, item))
    }

    fn start_samples(&mut self, track: TrackNum, grid: SeriesGrid) -> Result<(), W::Error> {
        self.does(|writer| writer.start_samples(track, grid))
    }

    fn push_flagged<T: FeedSample>(&mut self, track: TrackNum, values: &[T], flags: u32) -> Result<(), W::Error> {
        self.does(|writer| writer.push_flagged(track, values, flags))
    }

    fn push_levels(&mut self, batch: &LevelsBatch) -> Result<(), W::Error> {
        self.does(|writer| writer.push_levels(batch))
    }

    fn gap(&mut self, gap: Gap) -> Result<(), W::Error> {
        self.does(|writer| writer.gap(gap))
    }

    fn mark(&mut self, track: TrackNum, until: Tick) -> Result<(), W::Error> {
        self.does(|writer| writer.mark(track, until))
    }

    fn late(&mut self, late: Late) -> Result<(), W::Error> {
        self.does(|writer| writer.late(late))
    }

    fn end(&mut self, track: TrackNum, how: &HowOwned) -> Result<(), W::Error> {
        self.does(|writer| writer.end(track, how))
    }
}
