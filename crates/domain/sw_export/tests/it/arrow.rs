//! Samples and events as Arrow files (FILE-20), read back by the reader of the arrow crates and held against what the
//! reader of the Python package gives of the same project.

use crate::series::{asked, record, session, shape};
use crate::{chosen, on, origin, previewed, write};
use arrow_array::cast::AsArray as _;
use arrow_array::types::{DurationNanosecondType, Int16Type, Int32Type, Int64Type, UInt16Type, UInt64Type};
use arrow_array::{Array as _, ArrowPrimitiveType, RecordBatch};
use arrow_ipc::reader::FileReader;
use arrow_schema::{DataType, Schema};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use sw_can::{FrameDescriber, carrying_frames};
use sw_capture::{Captures, SessionClock, Tick, TrackHints};
use sw_describe::Describers;
use sw_export::{ExportError, Modules, Opened, Origin, WriteError, offers, open};
use sw_project_reader::{Project, Span, Values};
use sw_py_testkit::{FIRST_SAMPLES, GAP_END, GAP_START, LATE, PROJECT, SAMPLES, STARTED, number};
use sw_session::Tapes;
use sw_session_api::{ExportKind, ExportShown, ExportWhatOwned, ItemsExport, SeriesExportOwned};
use sw_sound::SoundFile;
use sw_sound_testkit::Clip;
use ww_api::prelude::MaxLen;
use ww_si::{Magnitude, Nanos};
use ww_tape::Element;

/// Nanoseconds a second.
const SECOND: i64 = 1_000_000_000;
/// Nanoseconds from a sample of the made project, and of [session], to the next.
const PERIOD: i64 = 1_000_000;

/// A file as it is read back.
struct Read {
    schema: Schema,
    batches: Vec<RecordBatch>,
    footer: std::collections::HashMap<String, String>,
}

impl Read {
    fn of(opened: Opened) -> Self {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("track.arrow");
        write(opened, chosen("arrow", ""), &path, &on).expect("written");
        let file = std::fs::File::open(path).expect("the file");
        let reader = FileReader::try_new(file, None).expect("an Arrow file");
        let schema = reader.schema().as_ref().clone();
        let footer = reader.custom_metadata().clone();
        Self {
            schema,
            footer,
            batches: reader.map(|batch| batch.expect("a batch")).collect(),
        }
    }

    fn names(&self) -> Vec<&str> {
        self.schema.fields().iter().map(|field| field.name().as_str()).collect()
    }

    fn told(&self, field: &str, key: &str) -> Option<&str> {
        self.schema.field_with_name(field).expect("the field").metadata().get(key).map(String::as_str)
    }

    fn column<T: ArrowPrimitiveType>(&self, name: &str) -> Vec<Option<T::Native>> {
        let of = |batch: &RecordBatch| batch.column_by_name(name).expect("the column").as_primitive::<T>().iter().collect::<Vec<_>>();
        self.batches.iter().flat_map(of).collect()
    }

    fn numbers<T: ArrowPrimitiveType>(&self, name: &str) -> Vec<T::Native> {
        self.column::<T>(name).into_iter().map(|cell| cell.expect("a value")).collect()
    }

    fn runs(&self) -> Vec<Value> {
        let text = self.schema.metadata.get("eventfull.runs").expect("the runs");
        serde_json::from_str(text).expect("a JSON list")
    }

    /// `key` of each run.
    fn of_runs(&self, key: &str) -> Vec<Value> {
        self.runs().iter().map(|run| run[key].clone()).collect()
    }

    fn gaps(&self) -> Value {
        serde_json::from_str(&self.footer["eventfull.gaps"]).expect("a JSON list")
    }
}

/// The made project, opened to read only, and where a track of it comes from.
struct Made {
    captures: Captures,
    tapes: Tapes,
    reader: Project,
    _dir: tempfile::TempDir,
}

impl Made {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a scratch folder");
        sw_py_testkit::whole(dir.path()).expect("the project written");
        let clock = SessionClock::new([0; 16], Tick(0));
        let captures = carrying_frames(Captures::open_still(&dir.path().join(PROJECT), clock).expect("opened"));
        let tapes = Tapes::stored(captures.clone(), [0; 16]).expect("its tapes");
        let reader = Project::of(&tapes).expect("read");
        Self { captures, tapes, reader, _dir: dir }
    }

    /// The track `name` of the first run.
    fn track(&self, name: &str) -> sw_project_reader::Track {
        self.reader.run("first.csv").and_then(|run| run.track(name)).expect("a track")
    }

    fn reference(&self, name: &str) -> TrackRef {
        let run = self.reader.run("first.csv").expect("the run").id();
        TrackRef { run, track: self.track(name).id() }
    }

    fn file(&self, what: &ExportWhatOwned) -> Read {
        let origin = Origin::of(what, &self.tapes, ("Made".to_owned(), "0.0.0".to_owned())).expect("the runs read");
        Read::of(open(&self.captures, what, &origin, &describers()).expect("opened"))
    }

    /// From `start` to `stop` of the first run, in nanoseconds.
    fn span(start: i64, stop: i64) -> TimeRange {
        let at = |ns: i64| SessionTime::new(Nanos::new(STARTED + ns));
        TimeRange::new(at(start), at(stop)).expect("in order")
    }
}

fn describers() -> Describers {
    let mut all = Describers::default();
    all.register(Arc::new(FrameDescriber));
    all
}

/// The frames of `values` as places, from `from` on.
fn places(from: u64, count: usize) -> Vec<u64> {
    (from..).take(count).collect()
}

#[test]
fn the_runs_of_a_lane_stand_apart_with_their_names_their_starts_and_the_gap() {
    let made = Made::new();
    let what = ExportWhatOwned::Series(SeriesExportOwned {
        track: made.reference("ADC"),
        span: None,
        channels: MaxLen::default(),
    });
    let read = made.file(&what);
    assert_eq!(read.names(), ["run", "frame", "Level"]);
    assert_eq!(read.of_runs("name"), [json!("first.csv"), json!("again.csv"), json!("again.csv")]);
    let starts = [STARTED, STARTED + 39 * SECOND, STARTED + 49 * SECOND];
    assert_eq!(read.of_runs("start_unix_ns"), starts.map(|at| json!(at)));
    assert_eq!(read.of_runs("first_frame_ns"), [json!(0), json!(0), json!(0)]);
    let runs = read.numbers::<UInt16Type>("run");
    assert_eq!((runs[0], runs[SAMPLES - 1], runs[SAMPLES], runs[SAMPLES + 100]), (0, 0, 1, 2));
    for batch in &read.batches {
        let runs = batch.column(0).as_primitive::<UInt16Type>();
        assert!(runs.iter().all(|run| run == runs.iter().next().flatten()), "no batch holds two runs");
    }
    let stored: Vec<i16> = (0..SAMPLES).map(number).chain([0; 100]).chain([1; 100]).collect();
    assert_eq!(read.numbers::<Int16Type>("Level"), stored, "as stored");
    assert_eq!((read.told("Level", "scale"), read.told("Level", "offset")), (Some("1/1024"), Some("0")));
    let lost = u64::try_from((GAP_END - GAP_START) / PERIOD).expect("a gap");
    let mut frames = places(0, FIRST_SAMPLES);
    frames.extend(places(FIRST_SAMPLES as u64 + lost, SAMPLES - FIRST_SAMPLES));
    frames.extend(places(0, 100));
    frames.extend(places(0, 100));
    assert_eq!(read.numbers::<UInt64Type>("frame"), frames, "a gap is a jump, a run starts at 0");
    assert_eq!(read.gaps(), json!([[0, FIRST_SAMPLES, lost]]));
}

#[test]
fn a_span_of_samples_says_where_its_first_frame_is() {
    let made = Made::new();
    let span = Some(Made::span(2 * PERIOD, 5 * PERIOD));
    let what = ExportWhatOwned::Series(SeriesExportOwned { track: made.reference("ADC"), span, channels: MaxLen::default() });
    let read = made.file(&what);
    assert_eq!(read.numbers::<Int16Type>("Level"), [number(2), number(3), number(4)]);
    assert_eq!(read.numbers::<UInt64Type>("frame"), [0, 1, 2]);
    assert_eq!(read.of_runs("first_frame_ns"), [json!(2 * PERIOD)], "from the start of the run, not of the span");
}

#[test]
fn events_are_those_of_the_python_package_the_late_one_among_them() {
    let made = Made::new();
    let read = made.file(&ExportWhatOwned::Items(ItemsExport { track: made.reference("CAN"), span: None }));
    let events = made.track("CAN").events(Span::default()).expect("read");
    let columns = events.columns();
    let own: Vec<&str> = read.names().into_iter().filter(|name| *name != "run" && *name != "payload").collect();
    let theirs: Vec<&str> = columns.all().iter().map(|column| column.name.as_str()).filter(|name| *name != "payload").collect();
    assert_eq!(own, theirs);
    let durations = |name: &str| match columns.get(name).map(|column| &column.values) {
        Some(Values::Duration(times)) => times.clone(),
        other => panic!("{name} is no time: {other:?}"),
    };
    let starts = read.column::<DurationNanosecondType>("start");
    assert_eq!(starts, durations("start"));
    assert!(starts.contains(&Some(LATE)) && starts.is_sorted(), "{starts:?}");
    let lasting = read.column::<DurationNanosecondType>("duration");
    assert_eq!(lasting, durations("duration"));
    assert_eq!(lasting.last(), Some(&None), "the last frame has no end");
    let Some(Values::I64(ids)) = columns.get("id").map(|column| &column.values) else {
        panic!("whole numbers: {columns:?}")
    };
    assert_eq!(&read.column::<Int64Type>("id"), ids);
    assert_eq!(read.told("length", "unit"), Some("B"));
    let payloads = read.batches.iter().map(|batch| batch.column_by_name("payload").expect("the column").null_count());
    assert_eq!(payloads.sum::<usize>(), starts.len(), "every frame decodes");
}

#[test]
fn an_empty_range_of_events_is_a_file_with_all_columns() {
    let made = Made::new();
    let track = made.reference("CAN");
    let over = |start, stop| made.file(&ExportWhatOwned::Items(ItemsExport { track, span: Some(Made::span(start, stop)) }));
    // between the frames at 100 ms and at 200 ms
    let read = over(110 * PERIOD, 190 * PERIOD);
    let whole = made.file(&ExportWhatOwned::Items(ItemsExport { track, span: None }));
    assert_eq!(read.names(), whole.names());
    assert_eq!(read.batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 0);
    assert_eq!(read.of_runs("name"), [json!("first.csv")]);
    // a frame that starts before the range and lasts into it shows there
    assert_eq!(over(1, 2).numbers::<DurationNanosecondType>("start"), [0]);
}

#[test]
fn a_sound_of_24_bits_keeps_every_bit_in_32() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("deep.wav");
    let samples: [i64; 5] = [0, 1, -1, 8_388_607, -8_388_608];
    Clip { rate: 48_000, bytes: 3 }.wav_channels(&path, 1, &samples).expect("the clip written");
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let mut file = SoundFile::open_path(&path).expect("the clip opens");
    let track = sw_sound::write(&mut capture, &mut file, "deep.wav", Tick(0)).expect("the clip on a track").track;
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    let what = asked(TrackRef { run, track }, None, &[]);
    let read = Read::of(open(&captures, &what, &origin(), &Describers::default()).expect("opened"));
    let name = read.names()[2].to_owned();
    assert_eq!(read.schema.field(2).data_type(), &DataType::Int32);
    assert_eq!(read.told(&name, "scale"), Some("1/2147483648"));
    // a sound track stores them in the upper 24 bits
    let stored: Vec<i32> = samples.iter().map(|sample| i32::try_from(sample * 256).expect("24 bits")).collect();
    assert_eq!(read.numbers::<Int32Type>(&name), stored);
}

/// A series whose scale changes on the way.
fn rescaled() -> (Captures, TrackRef) {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let shape = shape(1, Element::I16, 1_000, Magnitude::ONE);
    let (track, mut series) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
    series.push_samples(&[2_i16]).expect("written");
    series.rescale(Magnitude::new(1, 1, 0, -2, 0)).expect("rescaled");
    series.push_samples(&[4_i16]).expect("written");
    drop(series);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    (captures, TrackRef { run, track })
}

#[test]
fn numbers_of_two_scales_are_refused_never_written_as_floats() {
    let (captures, track) = rescaled();
    let what = asked(track, None, &[]);
    let opened = open(&captures, &what, &origin(), &Describers::default()).expect("opened");
    let refused = write(opened, chosen("arrow", ""), Path::new("never.arrow"), &on);
    assert!(matches!(refused, Err(WriteError::Open(_))), "{refused:?}");
    assert!(!Path::new("never.arrow").exists());
    let shown = previewed(&captures, &what, &chosen("arrow", ""));
    assert!(shown.says_refused.is_some_and(|why| why.reason.contains("one exact scale")));
    let listed = offers(&Modules::built_in().expect("built in"), &captures, track.track);
    let of = |id: &str| {
        let id = format!("{}/{id}", sw_export::BUILT_IN);
        let offer = listed.iter().find(|offer| offer.kind == ExportKind::Series && offer.format.as_str() == id);
        offer
            .unwrap_or_else(|| panic!("{id} among {listed:?}"))
            .off
            .as_ref()
            .map(|why| why.as_str().to_owned())
    };
    assert!(of("arrow").is_some_and(|why| why.contains("one exact scale")));
    assert_eq!(of("csv"), None, "a table has the values");
}

#[test]
fn runs_of_other_scales_are_refused_with_the_way_out() {
    let captures = session();
    let first = record::<i16>(&captures, &shape(1, Element::I16, 1_000, Magnitude::ONE), &[(0, &[1, 2])]);
    let later = record::<i16>(
        &captures,
        &shape(1, Element::I16, 1_000, Magnitude::new(1, 1, 0, -2, 0)),
        &[(100 * PERIOD, &[3, 4])],
    );
    assert_eq!(later.track, first.track, "one lane");
    for (run, from) in [(first.run, 0), (later.run, 100 * PERIOD)] {
        let span = sw_capture::TickSpan::new(Tick(from), Tick(from + 2 * PERIOD)).expect("in order");
        captures.show_over(run, &[first.track], (captures.clock().key(), span)).expect("shown");
    }
    let opened = open(&captures, &asked(first, None, &[]), &origin(), &Describers::default()).expect("opened");
    let refused = write(opened, chosen("arrow", ""), Path::new("never.arrow"), &on);
    assert!(matches!(&refused, Err(WriteError::Export(ExportError::Module(_)))), "{refused:?}");
    let shown = previewed(&captures, &asked(first, None, &[]), &chosen("arrow", ""));
    assert!(shown.says_refused.is_some_and(|why| why.reason.contains("one by one")));
}

#[test]
fn the_look_before_shows_the_first_values_and_counts_the_rows_of_all_runs() {
    let made = Made::new();
    let what = ExportWhatOwned::Series(SeriesExportOwned {
        track: made.reference("ADC"),
        span: None,
        channels: MaxLen::default(),
    });
    let shown = previewed(&made.captures, &what, &chosen("arrow", ""));
    assert_eq!(shown.shown, ExportShown::Arrays);
    assert_eq!(shown.rows_total.map(|rows| rows.get()), Some(SAMPLES as u64 + 200), "a gap has no rows");
    assert!(!shown.rows.is_empty());
}
