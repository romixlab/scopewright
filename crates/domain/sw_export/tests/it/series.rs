//! The samples of a series as files (FILE-16).

use crate::{chosen, on, origin, write};
use core::num::{NonZeroU16, NonZeroU32};
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use sw_capture::{Captures, SeriesTrack, Tick, TickSpan, TrackHints};
use sw_describe::Describers;
use sw_export::api::{DataOwned, ShapeOwned, Stored, TrackOwned, ValuesOwned};
use sw_export::{OpenError, Opened, open};
use sw_exports_api::{ExportRefused, ExportWhatOwned, SeriesExportOwned};
use ww_api::prelude::MaxLen;
use ww_si::exact_units::Index;
use ww_si::{Magnitude, Nanos};
use ww_tape::Element;

/// Samples a second: one each millisecond.
const RATE: u32 = 1_000;
/// Nanoseconds from a sample to the next.
const PERIOD_NS: i64 = 1_000_000;

/// A series track of `channels` values of `element` at `rate`, each stored number worth `scale`.
pub(crate) fn shape(channels: u16, element: Element, rate: u32, scale: Magnitude) -> SeriesTrack<'static> {
    SeriesTrack {
        label: "ADC",
        dimensions: &[],
        channels: NonZeroU16::new(channels).expect("a channel"),
        element,
        rate: NonZeroU32::new(rate).expect("a rate"),
        scale,
    }
}

pub(crate) fn session() -> Captures {
    Captures::in_memory(sw_session_clock::SessionClock::new([7; 16], Tick(0))).expect("a store in memory")
}

/// Records a run of `shape` whose stretches of values start at the given ticks.
pub(crate) fn record<T>(captures: &Captures, shape: &SeriesTrack<'_>, stretches: &[(i64, &[T])]) -> TrackRef
where
    T: ww_tape::samples::Sample + Send + Sync + 'static,
{
    // each run of a test starts at a time of its own
    let first = stretches.first().expect("a stretch").0;
    let nonce = u64::try_from(first).expect("a time from 0 on") + 1;
    let mut capture = captures.begin(nonce).expect("a run");
    let run = capture.id();
    let (track, mut series) = capture.add_series(shape, Tick(first), TrackHints::default()).expect("a track");
    for (at, (tick, values)) in stretches.iter().enumerate() {
        if at > 0 {
            series.gap(Tick(*tick)).expect("a gap");
        }
        series.push_samples(values).expect("written");
    }
    drop(series);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    TrackRef { run, track }
}

/// What asks for `channels` of `track` from `span.0` to `span.1`, in nanoseconds.
pub(crate) fn asked(track: TrackRef, span: Option<(i64, i64)>, channels: &[u16]) -> ExportWhatOwned {
    let at = |ns: i64| SessionTime::new(Nanos::new(ns));
    let channels = channels.iter().map(|channel| Index::new(*channel)).collect();
    ExportWhatOwned::Series(SeriesExportOwned {
        track,
        span: span.map(|(from, to)| TimeRange::new(at(from), at(to)).expect("in order")),
        channels: MaxLen::new(channels).expect("a few channels"),
    })
}

fn opened(captures: &Captures, what: &ExportWhatOwned) -> Opened {
    open(captures, what, &origin(), &Describers::default()).expect("samples")
}

/// Every block of `opened`: the frames missing before it, and its values.
fn blocks(opened: &mut Opened) -> Vec<(u64, ValuesOwned)> {
    let mut out = Vec::new();
    while let Some(data) = opened.source_mut().next().expect("read") {
        let DataOwned::Samples { missing, values } = data else {
            panic!("samples")
        };
        out.push((missing, values));
    }
    out
}

/// The frames and the missing ones of the shape of `track`, and the type stored.
fn counts(track: &TrackOwned) -> (Stored, Option<u64>, Option<u64>) {
    let ShapeOwned::Samples { stored, frames, missing, .. } = &track.shape else {
        panic!("samples")
    };
    (*stored, *frames, *missing)
}

/// The CSV of `what` without its comments and names: the cells after the time of each row.
fn cells(captures: &Captures, what: &ExportWhatOwned) -> Vec<Vec<String>> {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("series.csv");
    write(opened(captures, what), chosen("csv", ""), &path, &on).expect("written");
    let text = std::fs::read_to_string(path).expect("text");
    let rows = text.lines().filter(|line| !line.starts_with('#')).skip(1);
    rows.map(|line| line.split(',').skip(1).map(str::to_owned).collect()).collect()
}

#[test]
fn two_channels_with_a_gap_keep_it_missing() {
    let captures = session();
    let shape = shape(2, Element::I16, RATE, Magnitude::ONE);
    let track = record::<i16>(&captures, &shape, &[(0, &[1, -1, 2, -2]), (5 * PERIOD_NS, &[3, -3])]);
    let what = asked(track, None, &[]);
    let mut opened = opened(&captures, &what);
    assert_eq!(counts(opened.source().track()), (Stored::I16, Some(6), Some(3)));
    let expected = [(0, ValuesOwned::I16(vec![1, -1, 2, -2])), (3, ValuesOwned::I16(vec![3, -3]))];
    assert_eq!(blocks(&mut opened), expected);
    let rows = cells(&captures, &what);
    assert_eq!(rows.len(), 4, "one row stands for the gap: {rows:?}");
    assert!(rows[2].iter().all(|cell| cell.parse::<f64>().is_err()), "never zeros: {rows:?}");
}

#[test]
fn a_span_that_starts_inside_a_chunk_starts_at_its_first_sample_and_keeps_a_gap_at_its_end() {
    let captures = session();
    let shape = shape(2, Element::I16, RATE, Magnitude::ONE);
    let values: Vec<i16> = (0..10).flat_map(|k| [k, 100 + k]).collect();
    let track = record::<i16>(&captures, &shape, &[(0, &values)]);
    let span = (PERIOD_NS + PERIOD_NS / 2, 4 * PERIOD_NS);
    let mut middle = opened(&captures, &asked(track, Some(span), &[1]));
    let ShapeOwned::Samples { first, .. } = &middle.source().track().shape else {
        panic!("samples")
    };
    assert_eq!((*first, middle.source().track().clock.start), (2 * PERIOD_NS, span.0));
    assert_eq!(blocks(&mut middle), [(0, ValuesOwned::I16(vec![102, 103]))]);
    let mut end = opened(&captures, &asked(track, Some((8 * PERIOD_NS, 13 * PERIOD_NS)), &[0]));
    assert_eq!(counts(end.source().track()), (Stored::I16, Some(5), Some(3)));
    assert_eq!(blocks(&mut end), [(0, ValuesOwned::I16(vec![8, 9])), (3, ValuesOwned::I16(Vec::new()))]);
}

#[test]
fn a_whole_number_past_what_a_double_holds_comes_out_digit_for_digit() {
    let captures = session();
    let shape = shape(1, Element::I64, RATE, Magnitude::ONE);
    let track = record::<i64>(&captures, &shape, &[(0, &[9_007_199_254_740_993, -9_007_199_254_740_995])]);
    let rows = cells(&captures, &asked(track, None, &[]));
    assert_eq!(rows, [["9007199254740993"], ["-9007199254740995"]]);
}

#[test]
fn a_scaled_track_keeps_its_counts_and_its_cells_are_exact() {
    let captures = session();
    // 2^-15, as full-scale 16-bit sound.
    let shape = shape(1, Element::I16, RATE, Magnitude::new(1, 1, 0, -15, 0));
    let track = record::<i16>(&captures, &shape, &[(0, &[3, -16384])]);
    let what = asked(track, None, &[]);
    let mut opened = opened(&captures, &what);
    let ShapeOwned::Samples { channels, .. } = &opened.source().track().shape else {
        panic!("samples")
    };
    let scale = channels[0].scale.expect("a scale");
    assert_eq!((scale.factor_num, scale.factor_den, scale.offset_num), (1, 32_768, 0));
    assert_eq!(blocks(&mut opened), [(0, ValuesOwned::I16(vec![3, -16384]))]);
    assert_eq!(cells(&captures, &what), [["0.000091552734375"], ["-0.5"]]);
}

#[test]
fn runs_of_different_rates_are_refused() {
    let captures = session();
    let slow = shape(1, Element::I16, RATE, Magnitude::ONE);
    let fast = shape(1, Element::I16, 2 * RATE, Magnitude::ONE);
    let track = record::<i16>(&captures, &slow, &[(0, &[1, 2])]);
    let later = record::<i16>(&captures, &fast, &[(100 * PERIOD_NS, &[3, 4])]);
    assert_eq!(later.track, track.track, "one lane");
    // each run over its own time, so that neither hides the other
    for (run, from) in [(track.run, 0), (later.run, 100 * PERIOD_NS)] {
        let span = TickSpan::new(Tick(from), Tick(from + 2 * PERIOD_NS)).expect("in order");
        captures.show_over(run, &[track.track], (captures.clock().key(), span)).expect("shown");
    }
    let everything = TickSpan::new(Tick(0), Tick(200 * PERIOD_NS)).expect("in order");
    let shown = sw_jobs::series::shown_over(&captures, track.track, everything).expect("read");
    assert!(
        [track.run, later.run].iter().all(|run| shown.iter().any(|(of, _)| of == run)),
        "both runs drawn: {shown:?}"
    );
    let why = open(&captures, &asked(track, None, &[]), &origin(), &Describers::default()).err();
    assert!(matches!(why, Some(OpenError::Refused(ExportRefused::MixedRates))), "{why:?}");
}

#[test]
fn a_span_counts_no_frame_past_its_end_where_a_period_is_no_whole_tick() {
    let captures = session();
    // 62500 / 3 ns a sample: the ticks are 0, 20833, 41666 and 62500.
    let shape = shape(1, Element::I16, 48_000, Magnitude::ONE);
    let track = record::<i16>(&captures, &shape, &[(0, &[1, 2, 3, 4])]);
    let mut middle = opened(&captures, &asked(track, Some((20_000, 62_500)), &[]));
    assert_eq!(counts(middle.source().track()), (Stored::I16, Some(2), Some(0)));
    assert_eq!(blocks(&mut middle), [(0, ValuesOwned::I16(vec![2, 3]))]);
}

#[test]
fn samples_of_two_scales_go_out_as_doubles_and_say_that_they_are_rounded() {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let shape = shape(1, Element::I16, RATE, Magnitude::ONE);
    let (track, mut series) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
    series.push_samples(&[2_i16]).expect("written");
    series.rescale(Magnitude::new(1, 1, 0, -2, 0)).expect("rescaled");
    series.push_samples(&[4_i16]).expect("written");
    drop(series);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    let mut opened = opened(&captures, &asked(TrackRef { run, track }, None, &[]));
    assert_eq!(counts(opened.source().track()), (Stored::F64, Some(2), Some(0)));
    assert_eq!(opened.source().losses().len(), 1, "one channel, one loss");
    assert_eq!(blocks(&mut opened), [(0, ValuesOwned::F64(vec![2.0])), (0, ValuesOwned::F64(vec![1.0]))]);
}

#[test]
fn a_complex_channel_is_two_i_and_q() {
    let captures = session();
    let shape = shape(1, Element::ComplexI16, RATE, Magnitude::ONE);
    let track = record::<i16>(&captures, &shape, &[(0, &[1, -2, 3, -4])]);
    let mut opened = opened(&captures, &asked(track, None, &[]));
    let ShapeOwned::Samples { channels, .. } = &opened.source().track().shape else {
        panic!("samples")
    };
    let names: Vec<_> = channels.iter().map(|channel| channel.name.as_str()).collect();
    assert_eq!(names, ["Level I", "Level Q"]);
    assert_eq!(blocks(&mut opened), [(0, ValuesOwned::I16(vec![1, -2, 3, -4]))]);
}

#[test]
fn booleans_go_out_as_bytes_and_the_channel_says_so() {
    let captures = session();
    let shape = shape(1, Element::Bool, RATE, Magnitude::ONE);
    let track = record::<bool>(&captures, &shape, &[(0, &[true, false, true])]);
    let mut opened = opened(&captures, &asked(track, None, &[]));
    assert_eq!(counts(opened.source().track()), (Stored::U8, Some(3), Some(0)));
    let ShapeOwned::Samples { channels, .. } = &opened.source().track().shape else {
        panic!("samples")
    };
    assert!(channels[0].description.contains("boolean"), "{}", channels[0].description);
    assert_eq!(blocks(&mut opened), [(0, ValuesOwned::U8(vec![1, 0, 1]))]);
}
