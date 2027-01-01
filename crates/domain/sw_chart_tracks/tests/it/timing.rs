//! Edge timing, eye and bathtub of made signals whose jitter and faults are known.

use crate::{Made, job};
use core::num::{NonZeroU16, NonZeroU32};
use serde_json::{Value, json};
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::BankOptions;
use sw_capture::{Capture, Captures, EventsTrack, SeriesTrack, Tick, Ticks, TrackHints};
use sw_chart_tracks::{ChartKind, EyeMask, Fields, Figure, From, Hexagon, NoChart, Progress, Spec, clocks_of, lanes_of, offers_of};
use sw_session_clock::SessionClock;
use sw_track_defs::{BankSignalShape, BankTrack};
use ve_chart_kinds::timing::{Bathtub, EdgeTiming};
use ww_si::Magnitude;
use ww_tape::Element;
use ww_tape::bank::SignalLevels;
use ww_tape::levels::GapCause;

/// Samples a second: one each 10 ns.
const RATE: u32 = 100_000_000;
/// From one sample to the next, in seconds.
const STEP: f64 = 1e-8;
/// The time of a bit, and of half a period of a clock: 100 samples.
const BIT: f64 = 1e-6;
/// How long the signal takes from one level to the other.
const RISE: f64 = 5e-8;
/// The deviation of the jitter put in.
const JITTER: f64 = 5e-9;
/// The tick of the first sample.
const START: i64 = 7_000;

/// Numbers that look random and are the same in every run.
pub(crate) struct Random(pub(crate) u64);

impl Random {
    pub(crate) fn next(&mut self) -> u64 {
        // xorshift64
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// About normal with a deviation of 1: twelve even numbers from 0 to 1 less their mean.
    pub(crate) fn normal(&mut self) -> f64 {
        (0..12).map(|_| (self.next() >> 11) as f64 / (1_u64 << 53) as f64).sum::<f64>() - 6.0
    }
}

/// The moments, in seconds from the first sample, at which a signal of `bits` that starts low changes, each with jitter.
fn changes(bits: impl IntoIterator<Item = bool>, random: &mut Random) -> Vec<f64> {
    let mut last = false;
    let mut changes = Vec::new();
    for (n, bit) in bits.into_iter().enumerate() {
        if bit != last {
            changes.push(n as f64 * BIT + JITTER * random.normal());
        }
        last = bit;
    }
    changes
}

/// So many bits, the first low so that the signal starts at rest.
fn data(count: usize, random: &mut Random) -> Vec<bool> {
    (0..count).map(|n| n > 0 && random.next() >> 63 == 1).collect()
}

/// `count` samples of a signal from 0 to 3.3 that changes at `changes`, in straight lines.
fn samples(changes: &[f64], count: usize) -> Vec<f32> {
    let mut next = 0;
    let value = |n: usize| {
        let time = n as f64 * STEP;
        while changes.get(next).is_some_and(|change| time > change + RISE / 2.0) {
            next += 1;
        }
        let way = changes.get(next).map_or(0.0, |change| ((time - change) / RISE + 0.5).max(0.0));
        let high = if next % 2 == 0 { way } else { 1.0 - way };
        (3.3 * high) as f32
    };
    (0..count).map(value).collect()
}

/// A run of lanes of samples.
pub(crate) struct Signals {
    pub(crate) captures: Captures,
    capture: Capture,
}

impl Signals {
    pub(crate) fn new() -> Self {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let capture = captures.begin(1).expect("a run");
        Self { captures, capture }
    }

    /// Adds a lane of `stretches`, each from its tick on.
    fn lane(&mut self, label: &str, stretches: &[(i64, &[f32])]) -> TrackRef {
        self.lane_of(label, (1, RATE), stretches)
    }

    /// As [Self::lane], of `channels` whose samples are in turn, and `rate` samples a second.
    pub(crate) fn lane_of(&mut self, label: &str, (channels, rate): (u16, u32), stretches: &[(i64, &[f32])]) -> TrackRef {
        let shape = SeriesTrack {
            label,
            dimensions: &[],
            channels: NonZeroU16::new(channels).expect("a channel"),
            element: Element::F32,
            rate: NonZeroU32::new(rate).expect("a rate"),
            scale: Magnitude::ONE,
        };
        let first = stretches.first().expect("a stretch").0;
        let (track, mut series) = self.capture.add_series(&shape, Tick(first), TrackHints::default()).expect("a track");
        for (n, (at, values)) in stretches.iter().enumerate() {
            if n > 0 {
                series.gap(Tick(*at)).expect("a gap");
            }
            series.push_samples(values).expect("written");
        }
        series.seal().expect("what was written is final");
        TrackRef { run: self.capture.id(), track }
    }

    pub(crate) fn figure(&self, spec: Spec) -> Result<Figure, NoChart> {
        job(&self.captures, spec)?.run(&Progress::default())
    }
}

/// The number at `at` of what was read.
pub(crate) fn number(read: &Value, at: &str) -> f64 {
    read.pointer(at).and_then(Value::as_f64).unwrap_or_else(|| panic!("no {at} in {read}"))
}

/// Whether two numbers differ by less than `share` of the second.
pub(crate) fn is_near(a: f64, b: f64, share: f64) -> bool {
    (a - b).abs() <= share * b.abs()
}

/// A clock of `periods`, and when it rises.
fn clock(periods: usize) -> (Vec<f32>, Vec<f64>) {
    let changes = changes((0..2 * periods).map(|n| n % 2 == 1), &mut Random(3));
    let rising = changes.iter().copied().step_by(2).collect();
    (samples(&changes, 200 * periods), rising)
}

#[test]
fn the_jitter_put_into_a_clock_is_read_as_from_the_plain_numbers() {
    let (values, rising) = clock(1_500);
    let mut signals = Signals::new();
    let lane = signals.lane("clock", &[(START, &values)]);
    let figure = signals.figure(Spec::new(ChartKind::EdgeTiming, lane)).expect("a chart");
    let plain = EdgeTiming::new(rising.clone()).read().expect("a clock");
    let read = &figure.read;
    assert_eq!(number(read, "/edges"), rising.len() as f64, "the rising edges alone");
    assert!(is_near(number(read, "/period_s/value"), plain.period.value, 1e-6), "{read}");
    assert!(is_near(number(read, "/error_s/rms/value"), plain.error.rms.value, 1e-2), "{read}");
    let (rms, error) = (number(read, "/error_s/rms/value"), number(read, "/error_s/rms/error"));
    assert!((rms - JITTER).abs() < 4.0 * error, "{rms} is not {JITTER} within {error}");

    // a point leads to the period that ends with its edge, on the session's time
    let (track, span) = figure.moment([0, 1], 10).expect("a stretch of samples");
    let edge = START + (rising[10] * 1e9).round() as i64;
    assert_eq!(track, lane.track);
    assert!((span.end().0 - edge).abs() <= 1 && span.start().0 < edge - 1_900, "{span:?} ends at {edge}");
    assert!(figure.items([0, 1], 10).is_empty() && figure.is_of_samples);
    assert!(figure.chart.notes.iter().any(|note| note.contains("midway")), "{:?}", figure.chart.notes);
}

#[test]
fn items_that_are_instants_are_edges_and_a_point_leads_to_its_item() {
    let mut made = Made::new(&EventsTrack {
        label: "pulses",
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "Text",
        item_wire: sw_items::WIRE,
        spans: false,
    });
    // every tenth pulse comes 3 µs late
    let at = |n: i64| 1_000 * n + if n % 10 == 9 { 3 } else { 0 };
    made.push((0..200).map(|n| ([at(n); 2], Vec::new())));
    let figure = made.figure(Spec::new(ChartKind::EdgeTiming, made.track())).expect("a chart");
    assert_eq!(number(&figure.read, "/edges"), 200.0);
    assert!(is_near(number(&figure.read, "/error_s/high"), 2.7e-6, 0.05), "{}", figure.read);
    assert_eq!(figure.items([0, 1], 19), [made.item(19)]);
    let ringed = figure.marked(&[made.item(19)]);
    assert_eq!(ringed.chart.panes[0].layers.len(), figure.chart.panes[0].layers.len() + 1, "the way back");
    assert!(figure.chart.notes.iter().any(|note| note.contains("each start counts")), "{:?}", figure.chart.notes);
}

#[test]
fn a_bathtub_finds_the_random_jitter_and_says_when_edges_are_too_few() {
    let mut random = Random(11);
    let bits = data(8_000, &mut random);
    let changes = changes(bits, &mut random);
    let values = samples(&changes, 800_000);
    let mut signals = Signals::new();
    let lane = signals.lane("data", &[(START, &values)]);
    let mut spec = Spec::new(ChartKind::Bathtub, lane);
    spec.settings.timing.bit = Some(1.01 * BIT);
    let figure = signals.figure(spec.clone()).expect("a chart");
    let timing = EdgeTiming::new(changes).clock(ve_chart_kinds::timing::Clock::Near(BIT)).read().expect("data");
    let plain = Bathtub::of(&timing).read().expect("a bathtub").margin.expect("random jitter");
    let random = number(&figure.read, "/margin/random_rms_s/value");
    assert!(is_near(random, plain.random.value, 0.02), "{random} is not {}", plain.random.value);
    assert!(is_near(random, JITTER, 0.25), "{random} is not {JITTER}");
    assert!(is_near(number(&figure.read, "/edges_a_bit"), 0.5, 0.05));
    // the latest edge is the last row of the first half
    let row = figure.moments[&[0, 0]].spans.len() - 1;
    assert_eq!(figure.moment([0, 0], row).expect("its edge").0, lane.track);

    let few = signals.lane("short", &[(START, &values[..50_000])]);
    let mut spec = Spec::new(ChartKind::Bathtub, few);
    spec.settings.timing.bit = Some(BIT);
    let why = signals.figure(spec).expect("the counted part").read["margin"]["none"].clone();
    assert!(why.as_str().is_some_and(|why| why.contains("at least 1000 needed")), "{why}");
}

/// A lane of 400 bits of which one has a dip in its middle, and that bit.
fn dipped(signals: &mut Signals) -> (TrackRef, usize) {
    let mut random = Random(5);
    let bits = data(400, &mut random);
    let bad = (200..400).find(|n| bits[n - 1] && bits[*n] && bits[n + 1]).expect("a high bit among high ones");
    let mut values = samples(&changes(bits, &mut random), 40_000);
    values[bad * 100 + 45..bad * 100 + 55].fill(1.65);
    (signals.lane("data", &[(START, &values)]), bad)
}

fn hexagon() -> Option<EyeMask> {
    let hexagon = Hexagon { tips: [0.3, 0.7], flat: [0.4, 0.6], levels: [1.0, 2.3] };
    Some(EyeMask { hexagon: Some(hexagon), limits: Some([-0.5, 4.0]) })
}

#[test]
fn a_hit_of_the_mask_leads_to_its_bit() {
    let mut signals = Signals::new();
    let (lane, bad) = dipped(&mut signals);
    let mut spec = Spec::new(ChartKind::Eye, lane);
    spec.settings.timing.mask = hexagon();
    let figure = signals.figure(spec.clone()).expect("an eye");
    let read = &figure.read;
    assert!(is_near(number(read, "/bit_s/value"), BIT, 1e-4), "{read}");
    assert_eq!(number(read, "/mask/bits_that_hit"), 1.0, "{read}");
    assert!(
        figure.chart.notes.iter().any(|note| note.contains("No bit time is set")),
        "{:?}",
        figure.chart.notes
    );
    let last = figure.chart.panes[0].layers.len() - 1;
    let (track, span) = figure.moment([0, last], 0).expect("the bit");
    let start = START + 1_000 * bad as i64;
    assert_eq!(track, lane.track);
    assert!(
        (span.start().0 - start).abs() < 20 && (span.end().0 - start - 1_000).abs() < 20,
        "{span:?} is bit {bad}"
    );

    // the clock given, on the time of the session
    spec.settings.timing.bit = Some(BIT);
    spec.settings.timing.bit_start = Some(START as f64 * 1e-9);
    let figure = signals.figure(spec.clone()).expect("an eye");
    assert_eq!(number(&figure.read, "/mask/bits_that_hit"), 1.0);
    let span = figure.moment([0, last], 0).expect("the bit").1;
    assert!((span.start().0 - start).abs() <= 1, "{span:?} is bit {bad}");

    // no mask, no hits
    spec.settings.timing.mask = None;
    assert!(signals.figure(spec).expect("an eye").moments.is_empty());
}

#[test]
fn a_clock_line_samples_the_bits() {
    let mut signals = Signals::new();
    let (lane, bad) = dipped(&mut signals);
    // it rises in the middle of each bit, and begins later than the signal
    let rises: Vec<f64> = (0..780).map(|n| (0.5 + 0.5 * f64::from(n)) * BIT).collect();
    let line = signals.lane("clock", &[(START + 2_000, &samples(&rises, 39_000))]);
    assert_eq!(clocks_of(signals.captures.store(), lane), [line]);
    assert_eq!(lanes_of(signals.captures.store()).len(), 2, "both are offered while they are recorded");
    let mut spec = Spec::new(ChartKind::Eye, lane);
    spec.from.push(From { track: line, fields: Fields::Known });
    spec.settings.timing.mask = hexagon();
    let figure = signals.figure(spec.clone()).expect("an eye");
    assert!(is_near(number(&figure.read, "/bit_s/value"), BIT, 1e-6));
    let last = figure.chart.panes[0].layers.len() - 1;
    let span = figure.moment([0, last], 0).expect("the bit").1;
    assert!((span.start().0 - START - 1_000 * bad as i64).abs() <= 1, "{span:?} is bit {bad}");

    spec.kind = ChartKind::EdgeTiming;
    assert!(matches!(signals.figure(spec), Err(NoChart::Lacks(ChartKind::EdgeTiming, _))), "it reads one lane");
}

#[test]
fn an_eye_is_of_the_longest_stretch_and_edges_are_of_all() {
    let mut random = Random(9);
    let changes = changes(data(300, &mut random), &mut random);
    let values = samples(&changes, 30_000);
    let mut signals = Signals::new();
    let later = START + 10_000_000;
    let lane = signals.lane("data", &[(START, &values[..10_000]), (later, &values)]);
    let mut spec = Spec::new(ChartKind::Eye, lane);
    spec.settings.timing.bit = Some(BIT);
    let figure = signals.figure(spec.clone()).expect("an eye");
    assert!(number(&figure.read, "/bits") > 280.0, "{}", figure.read);
    assert!(figure.chart.notes.iter().any(|note| note.contains("2 stretches")), "{:?}", figure.chart.notes);

    spec.kind = ChartKind::EdgeTiming;
    let figure = signals.figure(spec).expect("a chart");
    assert_eq!(number(&figure.read, "/runs"), 2.0, "no edge is made of the gap: {}", figure.read);
}

#[test]
fn a_lane_offers_the_charts_it_has_samples_or_items_for() {
    let mut signals = Signals::new();
    let lane = signals.lane("flat", &[(START, &[1.0; 100])]);
    let offers = offers_of(signals.captures.store(), lane);
    let has: Vec<ChartKind> = offers.iter().filter(|offer| offer.off.is_none()).map(|offer| offer.kind).collect();
    assert_eq!(
        has,
        [
            ChartKind::EdgeTiming,
            ChartKind::Eye,
            ChartKind::Bathtub,
            ChartKind::SpectralMask,
            ChartKind::Waterfall
        ]
    );
    let why = signals.figure(Spec::new(ChartKind::EdgeTiming, lane)).expect_err("nothing moves").to_string();
    assert!(why.contains("two levels"), "{why}");

    let frames = Made::new(&sw_can::frame_track(&[]));
    let offers = offers_of(frames.captures.store(), frames.track());
    assert!(
        offers.iter().filter(|offer| offer.kind.is_of_timing()).all(|offer| offer.off.is_some()),
        "{offers:?}"
    );
}

#[test]
fn the_settings_of_timing_read_as_they_were_written() {
    let track = TrackRef {
        run: Signals::new().capture.id(),
        track: sw_api_types::TrackId(1),
    };
    let mut eye = Spec::new(ChartKind::Eye, track);
    let timing = &mut eye.settings.timing;
    (timing.bit, timing.bit_start, timing.threshold, timing.channel, timing.mask) = (Some(1e-6), Some(-0.5), Some(1.2), 1, hexagon());
    let mut edges = Spec::new(ChartKind::EdgeTiming, track);
    let timing = &mut edges.settings.timing;
    (timing.bit, timing.hysteresis, timing.pause) = (Some(1e-6), Some(0.0), 8.0);
    (timing.edges, timing.quantity) = (Some(sw_chart_tracks::EdgesTaken::Falling), ve_chart_kinds::timing::Quantity::CycleToCycle);
    let mut bathtub = Spec::new(ChartKind::Bathtub, track);
    bathtub.settings.timing.target = 1e-9;
    for spec in [&eye, &edges, &bathtub] {
        assert_eq!(&Spec::read(&spec.json().to_string()).expect("a description"), spec);
    }

    let wrong = |spec: &Spec, input: Value| {
        let mut json = spec.json();
        json["input"] = input;
        Spec::read(&json.to_string()).expect_err("refused").field
    };
    assert_eq!(wrong(&eye, json!({ "bit_start": 1.0 })), "input.bit_start");
    assert_eq!(wrong(&eye, json!({ "mask": {} })), "input.mask");
    let outside = json!({ "hexagon": { "tips": [0.4, 0.6], "flat": [0.3, 0.7], "levels": [1.0, 2.0] } });
    assert_eq!(wrong(&eye, json!({ "mask": outside })), "input.mask.hexagon.flat");
    assert_eq!(wrong(&eye, json!({ "mask": { "limits": [2.0, 1.0] } })), "input.mask.limits");
    assert_eq!(wrong(&edges, json!({ "show": "phase" })), "input.show");
    assert_eq!(wrong(&bathtub, json!({ "target": 0.9 })), "input.target");
}

#[test]
fn each_change_of_a_signal_of_a_bank_is_an_edge_and_none_after_a_gap() {
    let mut signals = Signals::new();
    let wire = |name| BankSignalShape {
        scope: &[],
        name,
        width: NonZeroU16::MIN,
        levels: SignalLevels::Two,
    };
    let shape = BankTrack {
        label: "logic",
        dimensions: &[],
        signals: &[wire("data"), wire("clock")],
        early: Ticks(0),
    };
    let at = (Tick(START), BankOptions::default());
    let (track, mut bank) = signals.capture.add_bank(&shape, at, TrackHints::default()).expect("a bank");
    bank.push_word(0, Tick(START), 0).expect("in order");
    // a clock of 2 µs in two chunks, whose first level is no edge
    for n in 0..200_i64 {
        let at = Tick(START + 1_000 * n);
        bank.push_word(1, at, u64::from(n % 2 == 1)).expect("in order");
        if n == 100 {
            bank.advance(at).expect("in order");
            bank.seal().expect("a chunk");
        }
    }
    let end = START + 200_000;
    bank.gap(1, Tick(end), GapCause::LOST).expect("in order");
    bank.push_word(1, Tick(end + 50_000), 1).expect("in order");
    bank.advance(Tick(end + 60_000)).expect("in order");
    bank.seal().expect("a chunk");

    let lane = TrackRef { run: signals.capture.id(), track };
    let mut spec = Spec::new(ChartKind::EdgeTiming, lane);
    spec.settings.timing.channel = 1;
    let figure = signals.figure(spec.clone()).expect("a chart");
    assert_eq!(number(&figure.read, "/edges"), 100.0, "the rising edges, the level after the gap not among them");
    assert!(is_near(number(&figure.read, "/period_s/value"), 2e-6, 1e-9), "{}", figure.read);

    spec.settings.timing.channel = 2;
    assert!(matches!(signals.figure(spec), Err(NoChart::Lacks(..))), "the bank has two signals");
    assert!(matches!(signals.figure(Spec::new(ChartKind::Eye, lane)), Err(NoChart::Lacks(..))));
}
