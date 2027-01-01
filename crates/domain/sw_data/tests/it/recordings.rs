//! A sound taken in by the app's own readers into a sink made here (DATA-15): in place, and over the worker's two pipes.

use core::cell::Cell;
use core::ops::ControlFlow;
use core::pin::pin;
use core::task::{Context, Poll, Waker};
use core::time::Duration;
use eventfull_feed::{EventRef, FeedSample, LevelsBatch, RunsError, WriteItems};
use eventfull_feed_api::{Gap, HowOwned, Late, RunId};
use eventfull_reader_api::{BeginError, JobEnd, RecordingOwned, RecordingSink};
use eventfull_time::Tick;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use sw_data::import::{FileBytes, FileChange, ImportError, Importer, Looked, ReadAs, ReaderId, Recorded};
use sw_modules::InUse;
use ww_si::{Bytes, Millis};
use ww_tape::{DescribeOwned, ItemNum, SeriesGrid, TrackNum};

/// The samples of [`sound`].
const SAMPLES: u32 = 1_500_000;

/// A mono WAV file of [SAMPLES] 16-bit samples.
fn sound() -> Held {
    let data = SAMPLES * 2;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data");
    bytes.extend_from_slice(&data.to_le_bytes());
    bytes.extend((0..SAMPLES).flat_map(|k| u16::try_from(k % 30_000).expect("small").to_le_bytes()));
    Held { bytes, mark: "noon" }
}

/// A file as its bytes.
#[derive(Clone)]
struct Held {
    bytes: Vec<u8>,
    mark: &'static str,
}

impl FileBytes for Held {
    fn name(&self) -> &'static str {
        "take.wav"
    }

    fn size(&self) -> Bytes<u64> {
        Bytes::new(self.bytes.len() as u64)
    }

    fn mark(&self) -> String {
        self.mark.to_owned()
    }

    fn bytes(&mut self, at: Bytes<u64>, len: Bytes<u32>) -> io::Result<Vec<u8>> {
        let from = usize::try_from(at.get()).expect("a small file");
        Ok(self.bytes[from..from + len.get() as usize].to_vec())
    }

    fn unchanged(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Counts the values that come, and how the recording and the job ended.
#[derive(Default)]
struct Counts {
    values: Arc<AtomicU64>,
    ends: Vec<HowOwned>,
    is_whole: Option<bool>,
    /// Its disk is stuck once something came.
    is_stuck: bool,
}

struct Counting {
    values: Arc<AtomicU64>,
    is_stuck: bool,
}

impl RecordingSink for Counts {
    type Writer = Counting;

    fn begin(&mut self, _: &RecordingOwned, tracks: &[TrackNum]) -> Result<(RunId, Counting), BeginError> {
        assert_eq!(tracks.len(), 1, "a sound is one track");
        Ok((
            RunId { record: [1; 16], nonce: 1 },
            Counting { values: Arc::clone(&self.values), is_stuck: self.is_stuck },
        ))
    }

    fn end(&mut self, _: Counting, how: &HowOwned) -> Result<(), RunsError> {
        self.ends.push(how.clone());
        Ok(())
    }

    fn close(&mut self, over: JobEnd<'_>) -> Result<(), RunsError> {
        assert_eq!(self.is_whole, None, "told once how the job ended");
        self.is_whole = Some(matches!(over, JobEnd::Done(_)));
        Ok(())
    }
}

impl WriteItems for Counting {
    type Error = io::Error;

    fn poll_room(&mut self, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.is_stuck && self.values.load(Ordering::Relaxed) > 0 {
            Poll::Pending
        } else {
            Poll::Ready(Ok(()))
        }
    }

    fn define(&mut self, _: &DescribeOwned) -> io::Result<()> {
        Ok(())
    }

    fn restart(&mut self, _: TrackNum) -> io::Result<()> {
        Ok(())
    }

    fn begin_track(&mut self, _: TrackNum, first_item: ItemNum) -> io::Result<ItemNum> {
        Ok(first_item)
    }

    fn push(&mut self, _: TrackNum, _: EventRef<'_>) -> io::Result<()> {
        Err(io::Error::other("a sound has no events"))
    }

    fn start_samples(&mut self, _: TrackNum, _: SeriesGrid) -> io::Result<()> {
        Ok(())
    }

    fn push_flagged<T: FeedSample>(&mut self, _: TrackNum, values: &[T], _: u32) -> io::Result<()> {
        self.values.fetch_add(values.len() as u64, Ordering::Relaxed);
        Ok(())
    }

    fn push_levels(&mut self, _: &LevelsBatch) -> io::Result<()> {
        Err(io::Error::other("a sound has no digital signals"))
    }

    fn gap(&mut self, _: Gap) -> io::Result<()> {
        Err(io::Error::other("a whole file has no gap"))
    }

    fn mark(&mut self, _: TrackNum, _: Tick) -> io::Result<()> {
        Ok(())
    }

    fn late(&mut self, _: Late) -> io::Result<()> {
        Ok(())
    }

    fn end(&mut self, _: TrackNum, _: &HowOwned) -> io::Result<()> {
        Ok(())
    }
}

fn read_as() -> ReadAs {
    ReadAs {
        reader: ReaderId {
            module: sw_readers::MODULE.to_owned(),
            reader: sw_readers::SOUND.to_owned(),
        },
        settings: Vec::new(),
    }
}

/// The app's readers served over two pipes, as the worker's program serves them.
fn worker() -> Importer {
    Importer::played_by(|hears, says| {
        // it ends when the app is done with it
        eventfull_table_program::serve_readers_over(sw_readers::built_in(), hears, says, || Ok(())).ok();
    })
}

fn looked(file: &Held) -> Looked {
    let looked = Importer::in_place().look(&InUse::own().readers, &mut file.clone(), &read_as());
    looked.expect("a sound")
}

/// Takes `file` in by `importer` as it was `looked` at.
fn read(importer: &Importer, file: &mut Held, looked: &Looked) -> (Result<(), ImportError>, Counts) {
    let mut sink = Counts::default();
    let recorded = Recorded { read_as: &read_as(), looked };
    let read = importer.read_recordings(&InUse::own().readers, file, recorded, &mut sink, &|_| ControlFlow::Continue(()));
    (read.map(|_| ()), sink)
}

#[test]
fn every_sample_comes_in_place_and_over_pipes() {
    let mut file = sound();
    let looked = looked(&file);
    assert_eq!((looked.found.recordings.len(), looked.found.parts.len()), (1, 0));
    for (way, importer) in [("in place", Importer::in_place()), ("over pipes", worker())] {
        let (read, sink) = read(&importer, &mut file, &looked);
        read.unwrap_or_else(|error| panic!("{way}: {error}"));
        assert_eq!(sink.values.load(Ordering::Relaxed), u64::from(SAMPLES), "{way}");
        assert_eq!((sink.ends, sink.is_whole), (vec![HowOwned::Finished], Some(true)), "{way}");
    }
}

/// A stop is heard also while the disk takes nothing more.
#[test]
fn a_stop_ends_the_read_and_the_sink_is_told() {
    let mut file = sound();
    let looked = looked(&file);
    for (way, importer) in [("in place", Importer::in_place()), ("over pipes", worker())] {
        let mut sink = Counts { is_stuck: true, ..Counts::default() };
        let came = Arc::clone(&sink.values);
        let is_stopped = Cell::new(false);
        let go = |_| {
            is_stopped.set(is_stopped.get() || came.load(Ordering::Relaxed) > 0);
            if is_stopped.get() {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let recorded = Recorded { read_as: &read_as(), looked: &looked };
        let read = importer.read_recordings(&InUse::own().readers, &mut file, recorded, &mut sink, &go);
        assert!(matches!(read, Err(ImportError::Cancelled)), "{way}: {read:?}");
        assert_eq!(sink.is_whole, Some(false), "{way}: the sink knows that it is not whole");
        assert!(came.load(Ordering::Relaxed) < u64::from(SAMPLES), "{way}: not all of it came");
    }
}

#[test]
fn a_file_that_changed_since_the_look_begins_nothing() {
    let mut file = sound();
    let looked = looked(&file);
    file.mark = "one o'clock";
    let (read, sink) = read(&worker(), &mut file, &looked);
    assert!(matches!(read, Err(ImportError::Changed(FileChange::SinceLook))), "{read:?}");
    assert_eq!((sink.values.load(Ordering::Relaxed), sink.is_whole), (0, None));
}

/// A worker that is gone at once, and one that hears all and says nothing.
#[test]
fn a_worker_that_dies_or_is_silent_is_an_error_of_its_own() {
    let mut file = sound();
    let looked = looked(&file);
    let gone = Importer::played_by(|hears, says| drop((hears, says)));
    let deaf = Importer::played_by(|mut hears, says| {
        // until the app closes its end
        io::copy(&mut hears, &mut io::sink()).ok();
        drop(says);
    })
    .patience(Millis::new(40));
    for (way, importer) in [("gone", gone), ("silent", deaf)] {
        let (read, sink) = read(&importer, &mut file, &looked);
        assert!(!matches!(read, Ok(()) | Err(ImportError::Cancelled)), "{way}: {read:?}");
        assert_eq!(sink.values.load(Ordering::Relaxed), 0, "{way}: nothing came");
        assert_ne!(sink.is_whole, Some(true), "{way}");
    }
}

/// A page has one thread: it takes a sound in by many short turns, and what comes is the same.
#[test]
fn in_turns_the_same_comes_and_the_thread_is_free_in_between() {
    let mut file = sound();
    let looked = looked(&file);
    let mut sink = Counts::default();
    let recorded = Recorded { read_as: &read_as(), looked: &looked };
    // each look at this clock is a millisecond later: a turn has a few steps
    let clock = AtomicU64::new(0);
    let now = move || Duration::from_millis(clock.fetch_add(1, Ordering::Relaxed));
    let (importer, own) = (Importer::in_place(), InUse::own());
    let turns = {
        let go = |_| ControlFlow::Continue(());
        let mut read = pin!(importer.read_recordings_in_turns(&own.readers, &mut file, recorded, &mut sink, (&go, now)));
        let mut turns = 0;
        loop {
            turns += 1;
            match read.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Pending => {}
                Poll::Ready(ended) => break ended.map(|_| turns),
            }
        }
    };
    let turns = turns.expect("it is read");
    assert!(turns > 10, "{turns} turns for 3 MB");
    assert_eq!(sink.values.load(Ordering::Relaxed), u64::from(SAMPLES));
    assert_eq!((sink.ends, sink.is_whole), (vec![HowOwned::Finished], Some(true)));
}

/// A person who stops it is heard between two turns, and the sink is told.
#[test]
fn a_stop_is_heard_between_two_turns() {
    let mut file = sound();
    let looked = looked(&file);
    let mut sink = Counts::default();
    let came = Arc::clone(&sink.values);
    let recorded = Recorded { read_as: &read_as(), looked: &looked };
    let (importer, own) = (Importer::in_place(), InUse::own());
    let go = |_| {
        if came.load(Ordering::Relaxed) > 0 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let read = importer.read_recordings_in_turns(&own.readers, &mut file, recorded, &mut sink, (&go, || Duration::ZERO));
    let read = futures_lite::future::block_on(read);
    assert!(matches!(read, Err(ImportError::Cancelled)), "{read:?}");
    assert_eq!(sink.is_whole, Some(false));
    assert!(came.load(Ordering::Relaxed) < u64::from(SAMPLES), "not all of it came");
}
