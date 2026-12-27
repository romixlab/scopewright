//! Runs, tracks, samples, summaries and events of a whole project.

use crate::{Made, numbers, span};
use sw_project_reader::{ErrorKind, NoteKind, RunKind, Span, TrackKind, Values};
use sw_py_testkit::{FIRST_SAMPLES, GAP_END, GAP_START, LATE, RATE, SAMPLES, SCALE_SHIFT, STARTED, frame_start, number};

/// Nanoseconds from a sample to the next.
const PERIOD: i64 = 1_000_000_000 / RATE as i64;

#[test]
fn a_project_lists_its_runs_and_a_name_that_is_there_twice_is_told() {
    let made = Made::new();
    let project = made.whole();
    let names: Vec<&str> = project.runs().iter().map(|run| run.name()).collect();
    assert_eq!(names, ["first.csv", "again.csv", "again.csv"]);
    assert_eq!(project.notes(), []);
    let first = project.run("first.csv").expect("one run has the name");
    assert_eq!((first.kind(), first.tape(), first.is_open()), (RunKind::File, Some("morning"), false));
    assert_eq!(first.started().expect("read").map(|at| at.get()), Some(STARTED));
    let twice = project.run("again.csv").expect_err("two runs have the name");
    assert_eq!(twice.kind(), ErrorKind::Ambiguous);
    assert!(twice.text().contains("runs[1]") && twice.text().contains("runs[2]"), "{}", twice.text());
    let none = project.run("second").expect_err("no run has the name");
    assert_eq!(none.kind(), ErrorKind::Unknown);
}

#[test]
fn a_run_lists_its_tracks_with_what_they_hold() {
    let made = Made::new();
    let run = made.whole().run("first.csv").expect("a run");
    let tracks = run.tracks().expect("listed");
    let told: Vec<_> = tracks.iter().map(|track| (track.name(), track.kind())).collect();
    let expected = [
        ("ADC", TrackKind::Samples),
        ("Stereo", TrackKind::Samples),
        ("CAN", TrackKind::Events),
    ];
    assert_eq!(told, expected);
    let adc = run.track("ADC").expect("a track");
    assert_eq!(adc.rate().expect("read"), (RATE.into(), 1));
    assert_eq!(adc.samples(Span::default(), None).expect("laid out").lanes(), ["Level"]);
    let wrong = run.track("CAN").expect("a track").samples(Span::default(), None);
    assert_eq!(wrong.expect_err("events are no samples").kind(), ErrorKind::Refused);
    let wrong = adc.events(Span::default());
    assert_eq!(wrong.expect_err("samples are no events").kind(), ErrorKind::Refused);
}

#[test]
fn samples_come_as_recorded_with_the_gap_told() {
    let made = Made::new();
    let track = made.whole().run("first.csv").and_then(|run| run.track("ADC")).expect("a track");
    let samples = track.samples(Span::default(), None).expect("laid out");
    let all: Vec<i16> = (0..SAMPLES).map(number).collect();
    assert_eq!(numbers(&samples).expect("decoded"), all);
    let [gap] = samples.gaps() else {
        panic!("one gap: {:?}", samples.gaps())
    };
    assert_eq!(
        (gap.index.get(), gap.start.get(), gap.duration.get()),
        (FIRST_SAMPLES as u64, GAP_START, GAP_END - GAP_START)
    );
    assert_eq!(samples.notes().iter().map(|note| note.kind).collect::<Vec<_>>(), [NoteKind::Gap]);
    let mut scaled = vec![0.0; samples.len()];
    samples.scaled_into(&mut [&mut scaled]).expect("decoded");
    let worth = 2_f32.powi((-SCALE_SHIFT).into());
    assert!(scaled.iter().zip(&all).all(|(scaled, stored)| *scaled == f32::from(*stored) * worth));
    let mut times = vec![0.0; samples.len()];
    samples.times_into(&mut times).expect("room for all");
    assert_eq!(times[1], PERIOD as f64 / 1e9);
    assert_eq!(times[FIRST_SAMPLES], GAP_END as f64 / 1e9);
}

#[test]
fn a_span_takes_its_samples_and_tells_what_it_reaches_past() {
    let made = Made::new();
    let track = made.whole().run("first.csv").and_then(|run| run.track("ADC")).expect("a track");
    let inside = track.samples(span(2 * PERIOD, 5 * PERIOD), None).expect("laid out");
    assert_eq!(numbers(&inside).expect("decoded"), [number(2), number(3), number(4)]);
    assert_eq!(inside.start().map(|at| at.get()), Some(2 * PERIOD));
    assert_eq!((inside.gaps(), inside.notes()), (&[][..], &[][..]));
    // half before the gap ends and half after
    let over = track.samples(span(GAP_START + PERIOD, GAP_END + PERIOD), None).expect("laid out");
    assert_eq!(numbers(&over).expect("decoded"), [number(FIRST_SAMPLES)]);
    assert_eq!(over.gaps().iter().map(|gap| gap.index.get()).collect::<Vec<_>>(), [0]);
    let none = track.samples(span(GAP_START + PERIOD, GAP_END - PERIOD), None).expect("laid out");
    assert_eq!((none.len(), none.gaps().len()), (0, 1), "a span inside the gap is one gap");
}

#[test]
fn channels_come_one_row_each() {
    let made = Made::new();
    let track = made.whole().run("first.csv").and_then(|run| run.track("Stereo")).expect("a track");
    let samples = track.samples(Span::default(), None).expect("laid out");
    assert_eq!((samples.len(), samples.lanes().len()), (1_000, 2));
    let (mut left, mut right) = (vec![0_f32; 1_000], vec![0_f32; 1_000]);
    samples.read_into(&mut [&mut left, &mut right]).expect("decoded");
    assert!(
        left.iter()
            .zip(&right)
            .zip(0_u16..)
            .all(|((left, right), at)| (*left, *right) == (at.into(), -f32::from(at)))
    );
    let second = track.samples(Span::default(), Some(&[1])).expect("laid out");
    let mut only = vec![0_f32; 1_000];
    second.read_into(&mut [&mut only]).expect("decoded");
    assert_eq!(only, right);
    let none = track.samples(Span::default(), Some(&[2]));
    assert_eq!(none.expect_err("there are two").kind(), ErrorKind::Refused);
}

#[test]
fn an_overview_holds_the_reach_of_its_samples_and_the_gap_is_empty() {
    let made = Made::new();
    let track = made.whole().run("first.csv").and_then(|run| run.track("ADC")).expect("a track");
    let points = 305;
    let overview = track.overview(Span::default(), points).expect("read");
    assert_eq!((overview.min.len(), overview.min[0].len(), overview.max[0].len()), (1, points, points));
    // the summaries may reach a node past a point, never less than its samples do
    let worth = 2_f64.powi((-SCALE_SHIFT).into());
    let step = overview.step.get();
    for at in 0..SAMPLES {
        let tick = at as i64 * PERIOD + if at < FIRST_SAMPLES { 0 } else { GAP_END - GAP_START };
        let point = ((tick as f64 + 0.5 * PERIOD as f64) / step) as usize;
        let value = f64::from(number(at)) * worth;
        assert!(overview.min[0][point] <= value && value <= overview.max[0][point], "sample {at} in point {point}");
    }
    let middle = (((GAP_START + GAP_END) / 2) as f64 / step) as usize;
    assert!(overview.min[0][middle].is_nan() && overview.max[0][middle].is_nan(), "nothing was recorded there");
    assert_eq!(track.overview(Span::default(), usize::MAX).expect_err("too many").kind(), ErrorKind::TooMuch);
}

#[test]
fn events_come_as_typed_columns_with_the_late_one_in_its_place() {
    let made = Made::new();
    let track = made.whole().run("first.csv").and_then(|run| run.track("CAN")).expect("a track");
    let events = track.events(Span::default()).expect("read");
    let columns = events.columns();
    assert_eq!(columns.rows(), 21);
    let Some(Values::Duration(starts)) = columns.get("start").map(|column| &column.values) else {
        panic!("the starts are times: {columns:?}")
    };
    let mut expected: Vec<i64> = (0..20).map(frame_start).chain([LATE]).collect();
    expected.sort_unstable();
    assert_eq!(starts.iter().flatten().copied().collect::<Vec<_>>(), expected);
    let Some(Values::Duration(durations)) = columns.get("duration").map(|column| &column.values) else {
        panic!("the durations are times: {columns:?}")
    };
    assert_eq!((durations[0], durations[20]), (Some(100_000), None), "the last frame has no end");
    let Some(Values::I64(ids)) = columns.get("id").map(|column| &column.values) else {
        panic!("the identifiers are whole numbers: {columns:?}")
    };
    assert_eq!((ids[1], ids[3]), (Some(1), Some(0x7ff)), "the late frame is the fourth");
    let length = columns.get("length").expect("a length");
    assert_eq!(length.unit, "B");
    let Some(Values::Bytes(data)) = columns.get("data").map(|column| &column.values) else {
        panic!("the data are bytes: {columns:?}")
    };
    assert_eq!(data[2].as_deref(), Some(&[0, 1][..]));
    assert!(columns.get("payload").is_none(), "every frame decodes");
}

#[test]
fn a_span_of_events_takes_those_that_start_in_it() {
    let made = Made::new();
    let track = made.whole().run("first.csv").and_then(|run| run.track("CAN")).expect("a track");
    let events = track.events(span(frame_start(1), frame_start(3))).expect("read");
    assert_eq!(events.columns().rows(), 3, "two in time and the late one");
    let none = track.events(span(1, 2)).expect("read");
    assert_eq!(none.columns().rows(), 0);
    assert!(none.columns().get("id").is_some(), "the columns do not depend on the rows");
}

#[test]
fn reading_changes_no_file() {
    let made = Made::new();
    let before = std::fs::read(made.path("whole")).expect("read");
    let project = made.whole();
    let track = project.run("first.csv").and_then(|run| run.track("ADC")).expect("a track");
    numbers(&track.samples(Span::default(), None).expect("laid out")).expect("decoded");
    drop((track, project));
    assert_eq!(std::fs::read(made.path("whole")).expect("read"), before);
}
