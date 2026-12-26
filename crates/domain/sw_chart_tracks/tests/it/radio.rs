//! Constellation, spectral mask and waterfall of made signals whose faults, tones and levels are known.

use crate::Made;
use crate::timing::{Random, Signals, is_near, number};
use core::f64::consts::{FRAC_1_SQRT_2, PI, TAU};
use serde_json::{Value, json};
use sw_api_types::{TrackId, TrackRef};
use sw_capture::Tick;
use sw_chart_tracks::{ChartKind, MaskReference, Modulation, NoChart, Spec, offers_of};

/// Samples a second of a spectrum: a step of 250 Hz with 4096 points.
const RATE: u32 = 1_024_000;
/// The tick of the first sample.
const START: i64 = 5_000;

/// So many symbols of QPSK with a power of 1.
fn symbols(count: usize) -> Vec<[f64; 2]> {
    let mut random = Random(21);
    let mut part = || if random.next() >> 63 == 1 { FRAC_1_SQRT_2 } else { -FRAC_1_SQRT_2 };
    (0..count).map(|_| [part(), part()]).collect()
}

/// `count` samples of a tone of `hertz` with a height of 1.
fn tone(hertz: f64, count: usize) -> Vec<f32> {
    (0..count).map(|n| (TAU * hertz * n as f64 / f64::from(RATE)).cos() as f32).collect()
}

/// Whether a note of `figure` holds `words`.
fn notes(figure: &sw_chart_tracks::Figure, words: &str) -> bool {
    figure.chart.notes.iter().any(|note| note.contains(words))
}

#[test]
fn the_fault_put_into_a_constellation_is_the_first_named() {
    let mut noise = Random(4);
    let made = |[i, q]: [f64; 2]| [3.0 * i, 3.0 * 1.1 * q].map(|part| part + 0.02 * noise.normal());
    let samples: Vec<f32> = symbols(1_000).into_iter().flat_map(made).map(|part| part as f32).collect();
    let mut signals = Signals::new();
    let lane = signals.lane_of("iq", (2, 1_000_000), &[(START, &samples)]);
    let figure = signals.figure(Spec::new(ChartKind::Constellation, lane)).expect("a chart");
    let read = &figure.read;
    assert_eq!(number(read, "/symbols"), 1_000.0);
    assert_eq!(read["faults"]["named"][0]["fault"], "imbalance of I and Q", "{read}");
    // 1.1 is 0.83 dB
    assert!((number(read, "/faults/imbalance_db/value") - 0.828).abs() < 0.02, "{read}");
    assert!(notes(&figure, "Channel 1 is taken as I and channel 2 as Q"));
    assert!(notes(&figure, "each sample is taken as one symbol"));

    // a symbol, and its error beside it, lead to its time
    for layer in [[0, 1], [1, 0]] {
        let (track, span) = figure.moment(layer, 10).expect("the time of the symbol");
        assert_eq!((track, span.start(), span.end()), (lane.track, Tick(START + 9_500), Tick(START + 10_500)));
    }
}

#[test]
fn the_middle_of_a_symbol_is_found_and_can_be_given() {
    // 8 samples a symbol, the middle of the first at sample 3, and a smooth way from one to the next
    let sent = symbols(500);
    let value = |n: usize, part: usize| {
        let at = (n as f64 - 3.0) / 8.0;
        let before = at.floor().max(0.0) as usize;
        let (a, b) = (sent[before.min(499)][part], sent[(before + 1).min(499)][part]);
        a + (b - a) * (0.5 - 0.5 * (PI * (at - before as f64).max(0.0)).cos())
    };
    let samples: Vec<f32> = (0..4_000).flat_map(|n| [value(n, 0) as f32, value(n, 1) as f32]).collect();
    let mut signals = Signals::new();
    let lane = signals.lane_of("iq", (2, 8_000_000), &[(START, &samples)]);
    let mut spec = Spec::new(ChartKind::Constellation, lane);
    spec.settings.radio.symbol = Some(1e-6);
    let figure = signals.figure(spec.clone()).expect("a chart");
    let middle = (START as f64 + 3.0 * 125.0) * 1e-9;
    assert!((number(&figure.read, "/first_symbol_s") - middle).abs() < 63e-9, "{}", figure.read);
    assert!(number(&figure.read, "/error_rms") < 0.01, "{}", figure.read);
    assert!(notes(&figure, "where the error is the least"));

    // the middle of a later symbol gives the same ones
    spec.settings.radio.symbol_start = Some(middle + 7e-6);
    let figure = signals.figure(spec.clone()).expect("a chart");
    assert!((number(&figure.read, "/first_symbol_s") - middle).abs() < 1e-12, "{}", figure.read);

    spec.settings.radio.symbol = Some(1e-7);
    let why = signals.figure(spec).expect_err("fewer than a sample a symbol").to_string();
    assert!(why.contains("shorter than"), "{why}");
}

#[test]
fn a_tone_has_its_power_at_its_frequency_and_its_margin_to_the_mask() {
    let mut signals = Signals::new();
    let lane = signals.lane_of("sound", (1, RATE), &[(START, &tone(100_000.0, 65_536))]);
    let mut spec = Spec::new(ChartKind::SpectralMask, lane);
    // a tone spreads over three steps
    spec.settings.radio.bandwidth = Some(750.0);
    let figure = signals.figure(spec.clone()).expect("a spectrum");
    assert!(notes(&figure, "No mask is set") && figure.read["mask"].is_null());
    assert_eq!(number(&figure.read, "/highest/frequency_hz"), 100_000.0);
    assert!(
        (number(&figure.read, "/highest/level") + 3.0103).abs() < 0.01,
        "a sine of 1 has half a power: {}",
        figure.read
    );
    assert_eq!(number(&figure.read, "/bandwidth_hz"), 750.0);

    spec.settings.radio.mask = vec![[1_000.0, -10.0], [500_000.0, -10.0]];
    let figure = signals.figure(spec.clone()).expect("a chart");
    let mask = &figure.read["mask"];
    assert_eq!((&mask["verdict"], &mask["parts_over"]), (&json!("fails"), &json!(1)), "{mask}");
    assert!((number(mask, "/least_margin/margin_db") + 6.9897).abs() < 0.01, "{mask}");

    // of the highest level nothing else is near
    spec.settings.radio.reference = MaskReference::Highest;
    spec.settings.radio.mask = vec![
        [-50_000.0, -40.0],
        [-2_000.0, -40.0],
        [-2_000.0, 0.0],
        [2_000.0, 0.0],
        [2_000.0, -40.0],
        [50_000.0, -40.0],
    ];
    spec.settings.radio.center = 100_000.0;
    let figure = signals.figure(spec).expect("a chart");
    assert_eq!(figure.read["mask"]["verdict"], "passes", "{}", figure.read);
}

#[test]
fn a_signal_with_i_and_q_has_frequencies_below_the_middle() {
    let samples: Vec<f32> = (0..16_384)
        .map(|n| TAU * -200_000.0 * f64::from(n) / f64::from(RATE))
        .flat_map(|turn| [turn.cos() as f32, turn.sin() as f32])
        .collect();
    let mut signals = Signals::new();
    let lane = signals.lane_of("iq", (2, RATE), &[(START, &samples)]);
    let mut spec = Spec::new(ChartKind::SpectralMask, lane);
    spec.settings.radio.quadrature = Some(1);
    spec.settings.radio.bandwidth = Some(750.0);
    let figure = signals.figure(spec.clone()).expect("a spectrum");
    assert_eq!(number(&figure.read, "/highest/frequency_hz"), -200_000.0);
    assert!(
        number(&figure.read, "/highest/level").abs() < 0.01,
        "a turning arrow of 1 has a power of 1: {}",
        figure.read
    );

    // I alone does not tell the side
    spec.settings.radio.quadrature = None;
    let figure = signals.figure(spec).expect("a spectrum");
    assert_eq!(number(&figure.read, "/highest/frequency_hz"), 200_000.0);
}

#[test]
fn a_row_of_a_waterfall_is_a_time_and_a_gap_has_none() {
    let mut signals = Signals::new();
    let (low, high) = (tone(100_000.0, 32_768), tone(200_000.0, 32_768));
    let later = START + 64_000_000;
    let lane = signals.lane_of("sound", (1, RATE), &[(START, &low), (later, &high)]);
    let figure = signals.figure(Spec::new(ChartKind::Waterfall, lane)).expect("a waterfall");
    assert!(number(&figure.read, "/rows_not_recorded") > 10.0, "{}", figure.read);
    assert!(is_near(number(&figure.read, "/row_s"), 1e-3, 1e-9), "two halves of 1024 samples: {}", figure.read);

    let ve_chart::Plane::Xy(plane) = &figure.chart.panes[0].plane else {
        panic!("a spectrum")
    };
    let ve_chart::AxisOf::Own(levels) = &plane.y else {
        panic!("an axis of its own")
    };
    assert!(matches!(levels.range, ve_chart::Range::Fixed(span) if span.hi() < 3.0), "{levels:?}");

    // which column of the row at `tick` is the strongest
    let peak = |tick: i64| {
        let row = figure.row_at(Tick(tick))?;
        let own = figure.chart.panes[0].layers.len();
        let marked = figure.marked_with(&[], Some(row));
        let ve_chart::Mark::Line(line) = &marked.chart.panes[0].layers.get(own)?.mark else {
            return None;
        };
        let points = (0..line.len()).map(|n| line.point(n));
        points.max_by(|a, b| a[1].total_cmp(&b[1])).map(|point| point[0])
    };
    assert_eq!(peak(START + 10_000_000), Some(100_000.0));
    assert_eq!(peak(later + 10_000_000), Some(200_000.0));
    assert_eq!(peak(START + 50_000_000), None, "nothing was recorded there");
    assert_eq!(figure.row_at(Tick(START - 1_000_000)), None);

    let row = figure.row_at(Tick(later + 10_000_000)).expect("a row");
    let columns = 513;
    let (track, span) = figure.moment([1, 0], row * columns + 7).expect("its time");
    assert_eq!(track, lane.track);
    assert!(span.start().0 <= later + 10_000_000 && later + 10_000_000 < span.end().0, "{span:?}");
    assert_eq!(figure.row_of([1, 0], row * columns + 7), Some(row));
    assert_eq!(figure.row_of([0, 0], 7), None);
}

#[test]
fn a_lane_without_i_and_q_or_without_samples_says_what_it_lacks() {
    let mut signals = Signals::new();
    let lane = signals.lane_of("sound", (1, RATE), &[(START, &tone(1_000.0, 10))]);
    let offers = offers_of(signals.captures.store(), lane);
    let why = offers.iter().find(|offer| offer.kind == ChartKind::Constellation).and_then(|offer| offer.off);
    assert!(why.is_some_and(|why| why.contains("needs I and Q")), "{offers:?}");
    let few = signals.figure(Spec::new(ChartKind::Waterfall, lane));
    assert!(matches!(few, Err(NoChart::Lacks(ChartKind::Waterfall, _))), "ten samples have no spectrum");

    let frames = Made::new(&sw_can::frame_track(&[]));
    let offers = offers_of(frames.captures.store(), frames.track());
    assert!(
        offers.iter().filter(|offer| offer.kind.is_of_radio()).all(|offer| offer.off.is_some()),
        "{offers:?}"
    );
}

#[test]
fn the_settings_of_radio_read_as_they_were_written() {
    let track = TrackRef {
        run: Made::new(&sw_can::frame_track(&[])).track().run,
        track: TrackId(1),
    };
    let mut symbols = Spec::new(ChartKind::Constellation, track);
    let radio = &mut symbols.settings.radio;
    (radio.channel, radio.quadrature, radio.scheme) = (2, Some(0), Modulation::Qam64);
    (radio.symbol, radio.symbol_start, radio.levelled, radio.of_peak) = (Some(1e-6), Some(0.5), false, true);
    let mut mask = Spec::new(ChartKind::SpectralMask, track);
    let radio = &mut mask.settings.radio;
    (radio.points, radio.bandwidth, radio.center) = (Some(1_024), Some(1e5), 2.4e9);
    radio.mask = vec![[0.0, 0.0], [1e6, 0.0], [1e6, -20.0], [2e6, -40.0]];
    (radio.mirrored, radio.reference) = (true, MaskReference::Of(-3.5));
    let mut highest = mask.clone();
    highest.settings.radio.reference = MaskReference::Highest;
    let mut waterfall = Spec::new(ChartKind::Waterfall, track);
    waterfall.settings.radio.colours = Some([-90.0, -20.0]);
    for spec in [&symbols, &mask, &highest, &waterfall] {
        assert_eq!(&Spec::read(&spec.json().to_string()).expect("a description"), spec);
    }

    let wrong = |spec: &Spec, input: Value| {
        let mut json = spec.json();
        json["input"] = input;
        Spec::read(&json.to_string()).expect_err("refused").field
    };
    assert_eq!(wrong(&symbols, json!({ "symbol_start": 1.0 })), "input.symbol_start");
    assert_eq!(wrong(&symbols, json!({ "scheme": "3psk" })), "input.scheme");
    assert_eq!(wrong(&symbols, json!({ "quadrature": 0 })), "input.quadrature");
    assert_eq!(wrong(&waterfall, json!({ "points": 1000 })), "input.points");
    assert_eq!(wrong(&waterfall, json!({ "mask": [[0.0, 1.0], [1.0, 1.0]] })), "input.mask");
    assert_eq!(wrong(&mask, json!({ "mask": [[0.0, 1.0]] })), "input.mask");
    assert_eq!(wrong(&mask, json!({ "mask": [[1.0, 1.0], [0.0, 1.0]] })), "input.mask");
    assert_eq!(wrong(&mask, json!({ "mask": [[-1.0, 1.0], [2.0, 1.0]], "mirrored": true })), "input.mask");
    assert_eq!(wrong(&mask, json!({ "reference": "highest", "reference_level": 1.0 })), "input.reference_level");
}
