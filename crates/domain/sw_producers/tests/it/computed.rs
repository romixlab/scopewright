//! Series computed of others (TL-283): known results of made signals, with a gap, at two rates, over a recording that
//! grows, each read back from the store with the time of every sample.

use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use sw_capture::eventfull_store::{NumberBufs, RunOptions, SeriesWriter, Store};
use sw_capture::{Capture, Captures, RunId, SeriesTrack, Tick, TickSpan, TrackHints, TrackId};
use sw_producers::computed::{Computed, Error, Gains, Op, Other, SettingsOwned};
use sw_session_clock::SessionClock;
use ww_si::Magnitude;
use ww_tape::{Element, ItemNum};

/// A millisecond on the session's clock.
const MS: i64 = 1_000_000;

/// A series of `channels` channels, `rate` samples a second of 64-bit floats.
fn series(label: &str, channels: u16, rate: u32) -> SeriesTrack<'_> {
    SeriesTrack {
        label,
        dimensions: &[],
        channels: NonZeroU16::new(channels).expect("a channel"),
        element: Element::F64,
        rate: NonZeroU32::new(rate).expect("a rate"),
        scale: Magnitude::ONE,
    }
}

/// A store in memory with a run being written.
fn recording() -> (Captures, Capture) {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let capture = captures.begin(7).expect("a run");
    (captures, capture)
}

/// A series of `capture` from tick 0 that holds `samples`.
fn track(capture: &mut Capture, series: &SeriesTrack<'_>, samples: &[f64]) -> (TrackId, SeriesWriter) {
    let (track, mut writer) = capture.add_series(series, Tick(0), TrackHints::default()).expect("a track");
    if !samples.is_empty() {
        writer.push_samples(samples).expect("written");
    }
    (track, writer)
}

/// The settings of `op` over the first track and `second` of run `run`.
fn settings(op: Op, second: Option<(RunId, TrackId)>) -> SettingsOwned {
    SettingsOwned {
        op,
        second: second.map(|(run, track)| Other { run, track }),
        gains: Gains::default(),
        span: None,
        instance: 0,
        label: None,
    }
}

/// `settings` begun over `input`.
fn begun(store: &Arc<Store>, input: (RunId, TrackId), settings: &SettingsOwned) -> Result<Computed, Error> {
    let options = RunOptions { nonce: 8, ..RunOptions::deterministic() };
    Computed::begin(store, input, ((settings, None), options), None)
}

/// Every sample of `computed` with its time in milliseconds.
fn made(store: &Store, computed: &Computed) -> Vec<(i64, Vec<f64>)> {
    let track = computed.track();
    let held = store.read_run(computed.run()).expect("the result reads");
    let chain = held.chain_of(track);
    let (timeline, _) = chain.series_timeline(track).expect("its times");
    let end = chain.sealed_end(track).expect("its end").items;
    let channels = store
        .described(computed.run())
        .expect("described")
        .track_by_id(track)
        .map_or(1, |def| match &def.kind {
            ww_tape::TrackKindOwned::Series(series) => series.channels.0 as usize,
            _ => 1,
        });
    let mut samples = Vec::new();
    let mut take = |first: u64, values: &[f64]| {
        for (item, sample) in (first..).zip(values.chunks(channels)) {
            let tick = timeline.tick(ItemNum::new(item)).expect("a time");
            samples.push((tick / MS, sample.to_vec()));
        }
    };
    chain.visit_numbers(track, 0..end, &mut NumberBufs::default(), &mut take).expect("its samples");
    samples
}

/// The samples of a result of one channel.
fn values(store: &Store, computed: &Computed) -> Vec<(i64, f64)> {
    made(store, computed).into_iter().map(|(at, sample)| (at, sample[0])).collect()
}

#[test]
fn a_product_is_taken_sample_by_sample() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (volts, _first) = track(&mut capture, &series("volts", 1, 1000), &[1.0, 2.0, 3.0]);
    let (amps, _second) = track(&mut capture, &series("amps", 1, 1000), &[4.0, 5.0, -6.0]);
    let mut product = begun(store, (capture.id(), volts), &settings(Op::Product, Some((capture.id(), amps)))).expect("begun");
    let read = product.step().expect("a step");
    assert_eq!((read.read.get(), read.held.get()), (3, 3), "all of it");
    assert_eq!(values(store, &product), [(0, 4.0), (1, 10.0), (2, -18.0)]);
}

#[test]
fn a_slower_second_is_read_between_its_samples() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (fast, _first) = track(&mut capture, &series("fast", 1, 1000), &[0.0; 8]);
    let (slow, _second) = track(&mut capture, &series("slow", 1, 250), &[1.0, 5.0]);
    let mut sum = begun(store, (capture.id(), fast), &settings(Op::Sum, Some((capture.id(), slow)))).expect("begun");
    let read = sum.step().expect("a step");
    assert_eq!(
        values(store, &sum),
        [(0, 1.0), (1, 2.0), (2, 3.0), (3, 4.0), (4, 5.0)],
        "up to where the slow one reaches"
    );
    assert_eq!(read.read.get(), 5, "the rest waits, as the slow one is still recorded");
}

#[test]
fn a_faster_second_is_read_at_the_times_of_the_first() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (slow, _first) = track(&mut capture, &series("slow", 1, 250), &[10.0, 20.0, 30.0]);
    let ramp: Vec<f64> = (0..9).map(f64::from).collect();
    let (fast, _second) = track(&mut capture, &series("fast", 1, 1000), &ramp);
    let mut difference = begun(store, (capture.id(), slow), &settings(Op::Difference, Some((capture.id(), fast)))).expect("begun");
    difference.step().expect("a step");
    assert_eq!(values(store, &difference), [(0, 10.0), (4, 16.0), (8, 22.0)]);
}

#[test]
fn a_gap_of_the_second_is_a_gap_of_the_result() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (first, firsts) = track(&mut capture, &series("first", 1, 1000), &[1.0; 8]);
    let (second, mut writer) = track(&mut capture, &series("second", 1, 1000), &[1.0, 1.0]);
    writer.gap(Tick(5 * MS)).expect("a gap");
    writer.push_samples(&[3.0, 3.0]).expect("written");
    drop((firsts, writer));
    let run = capture.id();
    capture.close().expect("the input closed");
    let mut sum = begun(store, (run, first), &settings(Op::Sum, Some((run, second)))).expect("begun");
    let read = sum.step().expect("a step");
    assert_eq!(
        values(store, &sum),
        [(0, 2.0), (1, 2.0), (5, 4.0), (6, 4.0)],
        "no zero where the second has nothing"
    );
    assert_eq!(
        (read.read.get(), read.held.get()),
        (8, 8),
        "the end that the second does not reach is read and left out"
    );
}

#[test]
fn a_ratio_by_zero_is_a_gap() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (first, _first) = track(&mut capture, &series("first", 1, 1000), &[8.0; 4]);
    let (second, _second) = track(&mut capture, &series("second", 1, 1000), &[2.0, 0.0, 4.0, 8.0]);
    let mut ratio = begun(store, (capture.id(), first), &settings(Op::Ratio, Some((capture.id(), second)))).expect("begun");
    ratio.step().expect("a step");
    assert_eq!(values(store, &ratio), [(0, 4.0), (2, 2.0), (3, 1.0)]);
}

#[test]
fn an_integral_starts_anew_after_a_gap_and_a_derivative_has_no_value_there() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (input, mut writer) = track(&mut capture, &series("input", 1, 1000), &[1000.0, 1000.0, 3000.0]);
    writer.gap(Tick(10 * MS)).expect("a gap");
    writer.push_samples(&[2000.0, 2000.0]).expect("written");
    let input = (capture.id(), input);
    let mut integral = begun(store, input, &settings(Op::Integral, None)).expect("begun");
    integral.step().expect("a step");
    let expected = [(0, 0.0), (1, 1.0), (2, 3.0), (10, 0.0), (11, 2.0)];
    for ((at, value), (expected_at, expected)) in values(store, &integral).into_iter().zip(expected) {
        assert_eq!(at, expected_at);
        assert!((value - expected).abs() < 1e-9, "{value} at {at} ms, not {expected}");
    }
    assert_eq!(integral.written().get(), 5);
    let mut derivative = begun(store, input, &settings(Op::Derivative, None)).expect("begun");
    derivative.step().expect("a step");
    let expected = [(1, 0.0), (2, 2_000_000.0), (11, 0.0)];
    for ((at, value), (expected_at, expected)) in values(store, &derivative).into_iter().zip(expected) {
        assert_eq!(at, expected_at);
        assert!((value - expected).abs() < 1e-3, "{value} at {at} ms, not {expected}");
    }
    assert_eq!(derivative.written().get(), 3, "none at the first of each part");
}

#[test]
fn a_recording_is_followed_as_far_as_both_tracks_reach() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (first, mut firsts) = track(&mut capture, &series("first", 1, 1000), &[1.0; 4]);
    let (second, mut seconds) = track(&mut capture, &series("second", 1, 1000), &[1.0; 2]);
    let mut sum = begun(store, (capture.id(), first), &settings(Op::Sum, Some((capture.id(), second)))).expect("begun");
    let read = sum.step().expect("a step");
    assert_eq!((read.read.get(), read.held.get()), (2, 4), "two samples wait for the second track");
    seconds.push_samples(&[2.0; 4]).expect("written");
    let read = sum.step().expect("a step");
    assert_eq!((read.read.get(), read.held.get()), (4, 4));
    firsts.push_samples(&[1.0; 2]).expect("written");
    sum.step().expect("a step");
    let samples = values(store, &sum);
    assert_eq!(
        samples,
        [(0, 2.0), (1, 2.0), (2, 3.0), (3, 3.0), (4, 3.0), (5, 3.0)],
        "one stretch, no sample twice"
    );
}

#[test]
fn a_track_of_one_channel_goes_with_each_and_other_numbers_do_not_fit() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (two, _two) = track(&mut capture, &series("two", 2, 1000), &[1.0, 2.0, 3.0, 4.0]);
    let (one, _one) = track(&mut capture, &series("one", 1, 1000), &[10.0, 100.0]);
    let (three, _three) = track(&mut capture, &series("three", 3, 1000), &[0.0; 6]);
    let run = capture.id();
    for (first, second) in [(two, one), (one, two)] {
        let mut product = begun(store, (run, first), &settings(Op::Product, Some((run, second)))).expect("begun");
        product.step().expect("a step");
        assert_eq!(made(store, &product), [(0, vec![10.0, 20.0]), (1, vec![300.0, 400.0])]);
    }
    let refused = begun(store, (run, two), &settings(Op::Product, Some((run, three))));
    assert!(matches!(refused, Err(Error::Input(_))), "2 channels and 3 do not go together");
}

#[test]
fn a_span_bounds_what_is_read() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (input, _writer) = track(&mut capture, &series("input", 1, 1000), &[-1.0, -2.0, -3.0, -4.0]);
    let settings = SettingsOwned {
        span: TickSpan::new(Tick(MS), Tick(3 * MS)),
        ..settings(Op::Absolute, None)
    };
    let mut absolute = begun(store, (capture.id(), input), &settings).expect("begun");
    absolute.step().expect("a step");
    assert_eq!(values(store, &absolute), [(1, 2.0), (2, 3.0)]);
}

#[test]
fn a_result_is_found_again_with_both_inputs() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (first, _first) = track(&mut capture, &series("first", 1, 1000), &[1.0; 4]);
    let (second, _second) = track(&mut capture, &series("second", 1, 1000), &[1.0; 4]);
    let run = capture.id();
    let asked = settings(Op::Scale { factor: 2.0, offset: 1.0 }, None);
    let mut scaled = begun(store, (run, first), &asked).expect("begun");
    scaled.step().expect("a step");
    let found = Computed::of_run(store, scaled.run()).expect("a result");
    assert_eq!((found.input, found.settings, found.written), ((run, first), asked, 4));
    let asked = settings(Op::Sum, Some((run, second)));
    let sum = begun(store, (run, first), &asked).expect("begun");
    let record = store.run_record(sum.run()).expect("its record");
    let read = record.inputs.iter().flat_map(|input| &input.tracks).map(|track| track.identity.id());
    assert_eq!(read.collect::<Vec<_>>(), [first, second], "its record names what it read");
}
