//! The samples decoded into rows are those the store's own reader gives, at any span, lane and number of threads.

use super::*;
use core::num::{NonZeroU16, NonZeroU32};
use sw_capture::{Captures, ClockPlace, SeriesTrack, TrackHints};
use sw_session_clock::SessionClock;
use ww_tape::Element;

/// Samples a second: one each millisecond.
const RATE: u32 = 1_000;
/// Nanoseconds from a sample to the next.
const PERIOD: i64 = 1_000_000;
/// Every time a test has a sample at.
const ALL: (i64, i64) = (0, i64::MAX / 2);

/// A run of `channels` values of `element` whose stretches of numbers start at the given ticks, each number worth `scale`.
fn recorded<T: Sample + Send + Sync + 'static>(
    channels: u16,
    element: Element,
    scale: Magnitude,
    stretches: &[(i64, Vec<T>)],
) -> (Captures, SampleReader) {
    let captures = Captures::in_memory(SessionClock::new([3; 16], Tick(0))).expect("a store in memory");
    let shape = SeriesTrack {
        label: "ADC",
        dimensions: &[],
        channels: NonZeroU16::new(channels).expect("a channel"),
        element,
        rate: NonZeroU32::new(RATE).expect("a rate"),
        scale,
    };
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let first = stretches.first().expect("a stretch").0;
    let (track, mut series) = capture.add_series(&shape, Tick(first), TrackHints::default()).expect("a track");
    for (at, (tick, values)) in stretches.iter().enumerate() {
        if at > 0 {
            series.gap(Tick(*tick)).expect("a gap");
        }
        series.push_samples(values).expect("written");
    }
    drop(series);
    capture.close().expect("closed");
    let reader = SampleReader::open(captures.store(), run, track).expect("a series");
    (captures, reader)
}

fn span((start, end): (i64, i64)) -> TickSpan {
    TickSpan::new(Tick(start), Tick(end)).expect("in order")
}

fn pieces(reader: &SampleReader, range: (i64, i64)) -> Vec<SamplePiece> {
    reader.pieces(span(range), ClockPlace::SESSION).expect("laid out")
}

/// The numbers of `lanes` over `range`, a row for each.
fn decoded<T: Number>(reader: &SampleReader, range: (i64, i64), lanes: &[usize]) -> Result<Vec<Vec<T>>, SamplesError> {
    let pieces = pieces(reader, range);
    let count: u64 = pieces.iter().map(|piece| piece.len).sum();
    let mut rows = vec![vec![T::default(); room_of(Count::new(count))]; lanes.len()];
    let mut given: Vec<&mut [T]> = rows.iter_mut().map(Vec::as_mut_slice).collect();
    reader.decode_into(&pieces, lanes, &mut given)?;
    Ok(rows)
}

/// Lane `lane` of the samples of `range` as the store's own reader gives them, all at once.
fn by_store<T: Number>(reader: &SampleReader, range: Range<u64>, lane: usize) -> Vec<T> {
    let read = reader.chain().samples::<T>(reader.track, Some(range)).expect("readable");
    assert!(read.stopped.is_none(), "every chunk reads");
    let values = read.runs.iter().flat_map(|run| run.values.iter().skip(lane).step_by(reader.lanes()));
    values.copied().collect()
}

#[test]
fn a_long_track_decodes_in_many_jobs_as_the_store_reads_it() {
    let count = i32::try_from(SAMPLES_A_JOB.get() * 3 + 1_234).expect("a small count");
    let values: Vec<i16> = (0..count).flat_map(|at| [(at % 30_011) as i16, (at % 17) as i16 - 8]).collect();
    let (_captures, reader) = recorded(2, Element::I16, Magnitude::ONE, &[(0, values)]);
    assert!(reader.jobs(&pieces(&reader, ALL)).expect("cut").len() >= 3, "the samples are shared out");
    let rows = decoded::<i16>(&reader, ALL, &[1, 0]).expect("decoded");
    let all = 0..count as u64;
    assert_eq!(rows, [by_store::<i16>(&reader, all.clone(), 1), by_store(&reader, all, 0)]);
}

#[test]
fn a_span_takes_the_samples_from_its_start_to_before_its_end() {
    let values: Vec<i32> = (0..100).map(|at| at * 1_000_003).collect();
    let (_captures, reader) = recorded(1, Element::I32, Magnitude::ONE, &[(0, values.clone())]);
    let take = |from, to| decoded::<i32>(&reader, (from, to), &[0]).expect("decoded").remove(0);
    assert_eq!(take(10 * PERIOD, 20 * PERIOD), values[10..20]);
    assert_eq!(
        take(10 * PERIOD + 1, 20 * PERIOD + 1),
        values[11..21],
        "a sample just before the start is out, one just before the end in"
    );
    assert!(take(200 * PERIOD, 300 * PERIOD).is_empty(), "nothing was recorded then");
}

#[test]
fn a_gap_parts_the_pieces_and_the_rows_go_on_without_a_made_up_number() {
    let stretches = [(0, vec![1_i16, 2, 3]), (10 * PERIOD, vec![4, 5])];
    let (_captures, reader) = recorded(1, Element::I16, Magnitude::ONE, &stretches);
    let laid = pieces(&reader, ALL);
    let times: Vec<_> = laid.iter().map(|piece| (piece.start.0 / PERIOD, piece.end.0 / PERIOD, piece.len)).collect();
    assert_eq!(times, [(0, 3, 3), (10, 12, 2)]);
    assert!(laid[0].is_broken_before(&laid[1]), "7 ms are missing");
    assert_eq!(decoded::<i16>(&reader, ALL, &[0]).expect("decoded"), [[1, 2, 3, 4, 5]]);
}

#[test]
fn pieces_stand_on_the_clock_the_shift_leads_to() {
    let (_captures, reader) = recorded(1, Element::I16, Magnitude::ONE, &[(0, vec![1_i16, 2, 3])]);
    let laid = reader
        .pieces(span((1_000 + PERIOD, 1_000 + 2 * PERIOD)), ClockPlace::starting_at(Tick(1_000)))
        .expect("laid out");
    assert_eq!(
        laid.iter().map(|piece| (piece.first, piece.len, piece.start.0)).collect::<Vec<_>>(),
        [(1, 1, 1_000 + PERIOD)]
    );
}

#[test]
fn scaled_numbers_are_in_the_unit_of_the_track() {
    let half = Magnitude::new(1, 1, 0, -1, 0);
    let (_captures, reader) = recorded(2, Element::I16, half, &[(0, vec![10_i16, -3, 20, 5])]);
    let laid = pieces(&reader, ALL);
    let (mut left, mut right) = ([0.0_f32; 2], [0.0_f32; 2]);
    reader.scaled_into(&laid, &[0, 1], &mut [&mut left, &mut right]).expect("decoded");
    assert_eq!((left, right), ([5.0, 10.0], [-1.5, 2.5]));
}

#[test]
fn bits_are_booleans_and_one_when_scaled() {
    let (_captures, reader) = recorded(1, Element::Bool, Magnitude::ONE, &[(0, vec![true, false, true])]);
    assert_eq!(decoded::<bool>(&reader, ALL, &[0]).expect("decoded"), [[true, false, true]]);
    let mut scaled = [9.0_f32; 3];
    reader.scaled_into(&pieces(&reader, ALL), &[0], &mut [&mut scaled]).expect("decoded");
    assert_eq!(scaled, [1.0, 0.0, 1.0]);
}

#[test]
fn what_does_not_fit_is_refused() {
    let (_captures, reader) = recorded(1, Element::I16, Magnitude::ONE, &[(0, vec![1_i16, 2, 3])]);
    assert!(matches!(decoded::<i16>(&reader, ALL, &[1]), Err(SamplesError::NoLane { lane: 1, lanes: 1 })));
    let mut short = [0_i16; 2];
    let refused = reader.decode_into(&pieces(&reader, ALL), &[0], &mut [&mut short]);
    assert!(matches!(refused, Err(SamplesError::WrongRoom { samples }) if samples.get() == 3), "{refused:?}");
    assert!(decoded::<f32>(&reader, ALL, &[0]).is_err(), "the numbers are no floats");
    let past = SamplePiece { len: 9, ..pieces(&reader, ALL)[0] };
    let mut room = [0_i16; 9];
    let refused = reader.decode_into(&[past], &[0], &mut [&mut room]);
    assert!(matches!(refused, Err(SamplesError::NotHeld(ref missing)) if *missing == (3..9)), "{refused:?}");
}

#[test]
fn the_reach_of_the_points_is_that_of_their_samples() {
    let values: Vec<i16> = (0..100_000_i32).map(|at| ((at * 7_919) % 20_011 - 10_000) as i16).collect();
    let (_captures, reader) = recorded(1, Element::I16, Magnitude::ONE, &[(0, values.clone())]);
    let laid = pieces(&reader, ALL);
    for points in [1, 10, 100_000] {
        let axis = PointAxis {
            at: 0,
            frames: Count::new(100_000),
            points,
            samples_a_point_max: None,
        };
        let mut reach: Reach = vec![vec![None; points]];
        reader.reach(&laid[0], axis, &[0], &mut reach).expect("read");
        let across = values.len() / points;
        for (at, (point, samples)) in reach[0].iter().zip(values.chunks(across)).enumerate() {
            let (least, most) = point.expect("every point has samples");
            let (low, high) = (samples.iter().min().expect("some"), samples.iter().max().expect("some"));
            assert!(least <= f64::from(*low) && most >= f64::from(*high), "point {at} of {points} holds its samples");
            assert!(least >= -10_000.0 && most <= 10_010.0, "point {at} of {points} holds nothing else");
        }
    }
}

#[test]
fn a_point_reads_at_most_the_samples_it_may() {
    let axis = PointAxis {
        at: 10,
        frames: Count::new(100),
        points: 2,
        samples_a_point_max: Some(Count::new(4)),
    };
    let piece = SamplePiece {
        first: 1_000,
        len: 90,
        start: Tick(0),
        end: Tick(90),
        scale: Magnitude::ONE,
    };
    assert_eq!(axis.reads(&piece, 1_000..1_090).collect::<Vec<_>>(), [1_000..1_004, 1_040..1_044]);
    let all = PointAxis { samples_a_point_max: None, ..axis };
    assert_eq!(all.reads(&piece, 1_000..1_090).collect::<Vec<_>>(), vec![1_000..1_090]);
    assert_eq!([axis.point(0), axis.point(49), axis.point(50), axis.point(500)], [0, 0, 1, 1]);
}

#[test]
fn a_project_without_its_folder_of_files_says_so() {
    let root = tempfile::tempdir().expect("scratch");
    let path = root.path().join("alone.wwt");
    let clock = SessionClock::new([5; 16], Tick(0));
    let captures = Captures::open(&path, 0, clock).expect("a project");
    let shape = SeriesTrack {
        label: "ADC",
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::I16,
        rate: NonZeroU32::new(RATE).expect("a rate"),
        scale: Magnitude::ONE,
    };
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let (track, mut series) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
    series.push_samples(&[1_i16, 2, 3]).expect("written");
    drop(series);
    capture.close().expect("closed");
    captures.close().expect("closed");
    drop(captures);

    std::fs::remove_dir_all(sw_project_file::files_dir(&path)).expect("its samples lie beside it");
    let alone = Captures::open_still(&path, clock).expect("the project itself reads");
    let opened = SampleReader::open(alone.store(), run, track);
    assert!(matches!(opened, Err(SamplesError::NoFile)), "{opened:?}");
}
