//! A decoder of lines over digital lanes: channels of one lane and of two, gaps, a run that grows, and wires that do not fit.

use crate::{LATER, read_all, texts};
use std::sync::Arc;
use sw_capture::eventfull_store::SeriesWriter;
use sw_capture::{Capture, Captures, DEVICE_DIMENSION, RunId, SeriesTrack, Tick, TrackHints, TrackId};
use sw_decode::{
    ANSWER_MAX, DecodeError, Host, Pass, Place, Recipe, Source, Wire, WireError, check_wires, find_inputs, lines_behind, ports_for,
};
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, ItemType, Line, Output, Port, no_params};
use sw_lines::{Clean, Filter, LINES, Levels, LinesDecoder, OverLines, PaceOf, Reading, Setup};
use sw_session_clock::SessionClock;
use ww_si::{Count, Index, Magnitude, Nanos};
use ww_tape::Element;

/// Writes each step of its lines as text.
struct Teller;

impl LinesDecoder for Teller {
    fn step(&mut self, reading: &Reading, step: Clean, out: &mut dyn Output) {
        let (at, text) = match step {
            Clean::Level { at, levels } => (at, format!("{at} is {}", shown(reading, levels))),
            Clean::Change { at, levels } => (at, format!("{at} {}", shown(reading, levels))),
            Clean::Gap { from, to } => (from, format!("{from} to {to} unknown")),
            Clean::TakenOut { .. } | Clean::Held { .. } => return,
        };
        out.put("text", sw_decode_api::Span::at(reading.base.at(at)), text.as_bytes());
    }

    fn finish(&mut self, _reading: &Reading, _out: &mut dyn Output) {}
}

/// The levels of both lines, and which of those that are there are not known.
fn shown(reading: &Reading, levels: Levels) -> String {
    match levels.unknown() & reading.present {
        0 => format!("{:02b}", levels.value()),
        unknown => format!("{:02b} unknown {unknown:02b}", levels.value()),
    }
}

static TWO: [Line; 2] = [
    Line { name: "a", description: "The first.", needed: true },
    Line { name: "b", description: "The second.", needed: false },
];

fn make(_params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    let setup = Setup {
        filters: vec![Filter::Off; 2],
        pace: PaceOf::Bit(Nanos::new(1_000)),
    };
    Ok(Box::new(OverLines::new(&TWO, setup, Teller)))
}

pub(crate) fn recipe(wires: Vec<Wire>) -> Recipe {
    static INPUTS: [Port; 1] = [LINES];
    static OUTPUTS: [Port; 2] = [Port::linked("text", ItemType::of(&sw_items::ITEMS, "Text")), sw_lines::NOTES];
    let about = About::linked(("teller", "Teller"), "Tells its lines.", (&INPUTS, &OUTPUTS)).reading_lines(&TWO);
    Recipe {
        kind: Arc::new(DecoderKind::linked(about, no_params, make)),
        params: Vec::new(),
        host: Arc::new(Host::new(Place::App, ANSWER_MAX)),
        name: "decoder-1".to_owned(),
        wires,
    }
}

pub(crate) const fn wire(line: u8, source: u8, channel: u16) -> Wire {
    Wire {
        line: Index::new(line),
        source: Index::new(source),
        channel: Index::new(channel),
    }
}

/// A run with digital lanes at 100 MHz.
pub(crate) struct Lanes {
    captures: Captures,
    capture: Capture,
    tracks: Vec<TrackId>,
    writers: Vec<SeriesWriter>,
}

impl Lanes {
    /// Lanes of two channels, one that begins at each of `begins`.
    pub(crate) fn new(begins: &[i64]) -> Self {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        let (mut tracks, mut writers) = (Vec::new(), Vec::new());
        for (nth, begin) in begins.iter().enumerate() {
            let shape = SeriesTrack {
                label: &format!("logic[{nth}]"),
                dimensions: &[(DEVICE_DIMENSION, "la0")],
                channels: 2.try_into().expect("above 0"),
                element: Element::Bool,
                rate: 100_000_000.try_into().expect("above 0"),
                scale: Magnitude::ONE,
            };
            let (track, writer) = capture.add_series(&shape, Tick(*begin), TrackHints::default()).expect("a lane");
            tracks.push(track);
            writers.push(writer);
        }
        Self { captures, capture, tracks, writers }
    }

    /// Writes samples of both channels, channel 0 in bit 0.
    pub(crate) fn push(&mut self, lane: usize, samples: &[u8]) {
        let bits: Vec<bool> = samples.iter().flat_map(|sample| [sample & 1 != 0, sample & 2 != 0]).collect();
        self.writers[lane].push_samples(&bits).expect("written");
    }

    pub(crate) fn close(self) -> (Captures, RunId, Vec<TrackId>) {
        let run = self.capture.id();
        drop(self.writers);
        self.capture.close().expect("the run closes");
        (self.captures, run, self.tracks)
    }
}

/// What the teller says of `tracks`.
pub(crate) fn told((captures, run, tracks): &(Captures, RunId, Vec<TrackId>), wires: Vec<Wire>, nonce: u64) -> Vec<String> {
    let mut pass = Pass::begin(captures, &recipe(wires), (*run, tracks), nonce).expect("it begins");
    let output = pass.run();
    let stepped = read_all(&mut pass, None);
    assert_eq!(stepped.done.get(), 1_000);
    pass.finish().expect("it ends");
    texts(captures, output)
}

#[test]
fn a_decoder_reads_chosen_channels_of_one_lane() {
    let mut lanes = Lanes::new(&[1_000]);
    lanes.push(0, &[0, 0, 1, 1, 3, 2]);
    let run = lanes.close();
    assert_eq!(told(&run, vec![wire(0, 0, 0), wire(1, 0, 1)], 2), ["1000 is 00", "1020 01", "1040 11", "1050 10"]);
    // the channels crossed, and one alone
    assert_eq!(told(&run, vec![wire(0, 0, 1), wire(1, 0, 0)], 3), ["1000 is 00", "1020 10", "1040 11", "1050 01"]);
    assert_eq!(told(&run, vec![wire(0, 0, 1)], 4), ["1000 is 00", "1040 01"]);
}

#[test]
fn lines_of_two_lanes_are_joined_where_both_are_known() {
    let mut lanes = Lanes::new(&[1_000, 1_025]);
    lanes.push(0, &[0, 0, 0, 1, 1, 1, 0]);
    lanes.push(1, &[1, 1, 0, 1, 1, 1, 1, 1]);
    let run = lanes.close();
    assert_eq!(
        told(&run, vec![wire(0, 0, 0), wire(1, 1, 0)], 2),
        ["1025 is 10", "1030 11", "1045 01", "1055 11", "1060 10"]
    );
}

#[test]
fn lost_samples_are_a_gap_and_the_level_after_it_is_no_change() {
    let mut lanes = Lanes::new(&[0]);
    lanes.push(0, &[1, 1, 0]);
    // an hour later: the gap is passed at once
    let hour = 3_600_000_000_000;
    lanes.writers[0].gap(Tick(hour)).expect("a gap");
    lanes.push(0, &[1, 0]);
    let run = lanes.close();
    let gap = format!("30 to {hour} unknown");
    assert_eq!(
        told(&run, vec![wire(0, 0, 0)], 2),
        ["0 is 01", "20 00", &gap, &format!("{hour} is 01"), &format!("{} 00", hour + 10)]
    );
}

#[test]
fn lost_samples_are_a_gap_on_the_track_of_the_decoder() {
    let mut lanes = Lanes::new(&[0]);
    lanes.push(0, &[1, 1, 0]);
    lanes.writers[0].gap(Tick(1_000)).expect("a gap");
    lanes.push(0, &[1, 0]);
    let run = lanes.close();
    let mut pass = Pass::begin(&run.0, &recipe(vec![wire(0, 0, 0)]), (run.1, &run.2), 2).expect("it begins");
    let output = pass.run();
    read_all(&mut pass, None);
    pass.finish().expect("it ends");
    let text = [Port::linked("in", ItemType::of(&sw_items::ITEMS, "Text"))];
    let source = [Source { role: "decoder-1".to_owned(), path: "text".to_owned() }];
    let track = find_inputs(&run.0, output, (&text, &source)).expect("it reads").expect("it is there").remove(0);
    let gaps = run.0.store().gaps(output, track);
    let gaps: Vec<_> = gaps.iter().map(|gap| (gap.start().0, gap.end().0)).collect();
    // the decoder's own item says at 30 that the levels are not known
    assert_eq!(gaps, [(31, 1_000)]);
}

#[test]
fn a_run_that_grows_is_read_on_from_where_it_was() {
    let mut lanes = Lanes::new(&[0]);
    lanes.push(0, &[0; 100]);
    let mut pass = Pass::begin(&lanes.captures, &recipe(vec![wire(0, 0, 0)]), (lanes.capture.id(), &lanes.tracks), 2).expect("it begins");
    let output = pass.run();
    let read = read_all(&mut pass, Some(LATER)).read;
    assert_eq!(read, Count::new(100));
    lanes.push(0, &[1; 100]);
    assert_eq!(read_all(&mut pass, Some(LATER)).read, Count::new(200));
    let behind = lines_behind(&lanes.captures, (lanes.capture.id(), &lanes.tracks), Some(Nanos::new(1_500))).expect("it reads");
    assert_eq!(behind, Nanos::new(500));
    let (captures, ..) = lanes.close();
    read_all(&mut pass, None);
    pass.finish().expect("it ends");
    assert_eq!(texts(&captures, output), ["0 is 00", "1000 01"]);
}

#[test]
fn more_changes_than_a_batch_holds_all_arrive() {
    let mut lanes = Lanes::new(&[0]);
    let samples: Vec<u8> = (0..300_000_u32).map(|nth| u8::from(nth % 2 == 1)).collect();
    lanes.push(0, &samples);
    assert_eq!(told(&lanes.close(), vec![wire(0, 0, 0)], 2).len(), 300_000);
}

#[test]
fn wires_that_do_not_fit_are_refused() {
    let about = recipe(Vec::new()).kind.about.clone();
    let refused = |wires: &[Wire]| check_wires(&about, wires, 1).expect_err("refused").to_string();
    assert_eq!(refused(&[]), "this decoder reads lines: choose a channel for each of them");
    assert_eq!(refused(&[wire(1, 0, 0)]), "the decoder needs the line a");
    assert_eq!(refused(&[wire(0, 0, 0), wire(0, 0, 1)]), "two channels are given for the line a");
    assert_eq!(refused(&[wire(2, 0, 0)]), "the decoder has no line 2");
    assert_eq!(refused(&[wire(0, 1, 0)]), "no source 1 is given");
    let (captures, run, tracks) = Lanes::new(&[0]).close();
    let begun = Pass::begin(&captures, &recipe(vec![wire(0, 0, 2)]), (run, &tracks), 2);
    assert!(matches!(begun, Err(DecodeError::Wires(WireError::NoChannel { .. }))), "{begun:?}");
}

#[test]
fn a_digital_lane_is_found_for_the_lines_and_for_no_other_input() {
    let (captures, run, tracks) = Lanes::new(&[0, 0]).close();
    let source = |nth: usize| Source { role: "la0".to_owned(), path: format!("logic[{nth}]") };
    let sources = [source(1), source(0)];
    let kind = recipe(Vec::new()).kind;
    let ports = ports_for(&kind.about, 2);
    assert_eq!(find_inputs(&captures, run, (&ports, &sources)).expect("it reads"), Some(vec![tracks[1], tracks[0]]));
    let texts = [Port::linked("in", ItemType::of(&sw_items::ITEMS, "Text"))];
    let refused = find_inputs(&captures, run, (&texts, &sources[..1]));
    assert!(matches!(refused, Err(DecodeError::WrongItems { .. })), "{refused:?}");
}
