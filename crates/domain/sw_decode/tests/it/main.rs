//! A decoder over the tracks of a run in memory: what it is fed, and what comes of its outputs and its failures.

mod banks;
mod chain;
mod lines;
mod made;
mod rate;
mod stopped;

use std::sync::Arc;
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Capture, Captures, DEVICE_DIMENSION, EventsTrack, RunId, Tick, TrackHints, TrackId};
use sw_decode::{ANSWER_MAX, AppError, DecodeError, Host, Pass, Place, Recipe, Source, Stepped, find_inputs, items_held, sources_of};
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, NotAnItem, Output, Port, Span, no_params};
use sw_late_testkit::LateTrack;
use sw_session_clock::SessionClock;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

const TEXT: ItemType = ItemType::of(&sw_items::ITEMS, "Text");

/// The session time long after every item here.
const LATER: Nanos<i64> = Nanos::new(10_000_000_000);

/// Writes each item it is fed; `!` crashes it, `?` it cannot read, a gap it writes as `gap` at the last item.
struct Joiner {
    last: Span,
}

impl Decoder for Joiner {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        self.last = input.span;
        match input.item {
            b"?" => return Err(NotAnItem),
            b"!" => panic!("the test's crash"),
            item => out.put("joined", input.span, item),
        }
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, out: &mut dyn Output) {
        out.put("joined", self.last, b"gap");
    }

    fn finish(&mut self, _out: &mut dyn Output) {}
}

fn make(params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    if params.is_empty() {
        Ok(Box::new(Joiner { last: Span::at(Nanos::new(0)) }))
    } else {
        Err(BadParams("it takes none".to_owned()))
    }
}

static INPUTS: [Port; 2] = [Port::linked("a", TEXT), Port::linked("b", TEXT)];
static OUTPUTS: [Port; 1] = [Port::linked("joined", TEXT)];

static JOINER: DecoderKind = DecoderKind::linked(
    About::linked(("joiner", "Joiner"), "Writes the items of two tracks onto one.", (&INPUTS, &OUTPUTS)),
    no_params,
    make,
);

fn recipe() -> Recipe {
    Recipe {
        kind: Arc::new(JOINER.clone()),
        params: Vec::new(),
        host: Arc::new(Host::new(Place::App, ANSWER_MAX)),
        name: "decoder-1".to_owned(),
        wires: Vec::new(),
    }
}

fn source(path: &str) -> Source {
    Source { role: "pw0".to_owned(), path: path.to_owned() }
}

/// A run being written, with the tracks `a` and `b` of the device under `pw0`.
struct Written {
    captures: Captures,
    capture: Capture,
    tracks: Vec<TrackId>,
    a: EventsWriter,
    b: EventsWriter,
}

impl Written {
    fn new() -> Self {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        let (first, a) = track(&mut capture, "a");
        let (second, b) = track(&mut capture, "b");
        Self { captures, capture, tracks: vec![first, second], a, b }
    }

    fn run(&self) -> RunId {
        self.capture.id()
    }

    fn pass(&self) -> Pass {
        Pass::begin(&self.captures, &recipe(), (self.run(), &self.tracks), 2).expect("it begins")
    }

    /// Ends the run and gives its store, id and tracks.
    fn close(self) -> (Captures, RunId, Vec<TrackId>) {
        let run = self.capture.id();
        drop((self.a, self.b));
        self.capture.close().expect("the run closes");
        (self.captures, run, self.tracks)
    }
}

fn track(capture: &mut Capture, label: &str) -> (TrackId, EventsWriter) {
    let shape = EventsTrack {
        label,
        dimensions: &[(DEVICE_DIMENSION, "pw0")],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "Text",
        item_wire: sw_items::WIRE,
        spans: false,
    };
    capture.add_events(&shape, TrackHints::default()).expect("a track")
}

fn push(writer: &mut EventsWriter, at: i64, item: &str) {
    writer.push(Tick(at), Tick(at), 0, item.as_bytes()).expect("written");
}

/// Steps `pass` until it read all there is.
fn read_all(pass: &mut Pass, grows: Option<Nanos<i64>>) -> Stepped {
    loop {
        let stepped = pass.step(grows).expect("it reads");
        if stepped.all {
            return stepped;
        }
    }
}

/// The items on the track of the closed run `run`, as text.
fn texts(captures: &Captures, run: RunId) -> Vec<String> {
    let described = captures.store().described(run).expect("the run reads");
    let track = described.tracks.values().map(track_def_id).next().expect("it has a track");
    let held = captures.store().read_run(run).expect("the run reads");
    let chain = held.chain_of(track);
    let reads = chain.event_reads(track).expect("the track reads");
    let items = reads.iter_items(0..reads.end_ordinal());
    items.map(|item| String::from_utf8(item.expect("it reads").payload).expect("text")).collect()
}

#[test]
fn the_items_of_two_tracks_come_in_the_order_of_their_starts() {
    let mut written = Written::new();
    for (at, item) in [(10, "a1"), (30, "a2")] {
        push(&mut written.a, at, item);
    }
    for (at, item) in [(20, "b1"), (40, "b2")] {
        push(&mut written.b, at, item);
    }
    let (captures, run, tracks) = written.close();
    let mut pass = Pass::begin(&captures, &recipe(), (run, &tracks), 2).expect("it begins");
    let output = pass.run();
    assert_eq!(read_all(&mut pass, None).read.get(), 4);
    pass.finish().expect("it ends");
    assert_eq!(texts(&captures, output), ["a1", "b1", "a2", "b2"]);
}

#[test]
fn the_run_of_a_decoder_names_the_tracks_it_read() {
    let written = Written::new();
    let run = written.pass().run();
    let record = written.captures.store().run_record(run).expect("its record");
    let [read] = record.inputs.as_slice() else {
        panic!("one run read: {:?}", record.inputs)
    };
    let tracks: Vec<TrackId> = read.tracks.iter().map(|track| track.identity.id()).collect();
    assert_eq!((read.run, tracks), (written.run(), written.tracks));
}

#[test]
fn an_item_it_cannot_read_is_counted_and_the_next_is_decoded() {
    let mut written = Written::new();
    push(&mut written.a, 10, "?");
    push(&mut written.a, 20, "a");
    let (captures, run, tracks) = written.close();
    let mut pass = Pass::begin(&captures, &recipe(), (run, &tracks), 2).expect("it begins");
    let output = pass.run();
    assert_eq!(read_all(&mut pass, None).refused.get(), 1);
    pass.finish().expect("it ends");
    assert_eq!(texts(&captures, output), ["a"]);
}

#[test]
fn a_crash_of_the_decoder_ends_its_pass_alone() {
    let mut written = Written::new();
    push(&mut written.a, 10, "!");
    let (captures, run, tracks) = written.close();
    let mut pass = Pass::begin(&captures, &recipe(), (run, &tracks), 2).expect("it begins");
    let crashed = pass.step(None);
    assert!(matches!(crashed, Err(DecodeError::App(AppError::Crashed))), "{crashed:?}");
    pass.finish().expect("its tracks close");
    assert!(Pass::begin(&captures, &recipe(), (run, &tracks), 3).is_ok(), "the store goes on");
}

#[test]
fn outputs_that_are_refused_end_the_pass_and_those_before_stay() {
    let mut written = Written::new();
    push(&mut written.a, 10, "a1");
    let mut pass = written.pass();
    let output = pass.run();
    let mut asked = Vec::new();
    pass.pay_with(move |bytes| {
        asked.push(bytes.get());
        if asked == [26] {
            Ok(())
        } else {
            Err(format!("asked for {asked:?}"))
        }
    });
    read_all(&mut pass, Some(LATER));
    push(&mut written.a, 20, "a22");
    let full = pass.step(Some(LATER)).expect_err("it is refused");
    assert!(matches!(&full, DecodeError::Full(why) if why == "asked for [26, 27]"), "{full:?}");
    pass.finish().expect("its tracks close");
    assert_eq!(texts(&written.captures, output), ["a1"]);
}

#[test]
fn a_silent_input_holds_the_other_back_for_a_while_only() {
    let mut written = Written::new();
    push(&mut written.a, 10, "a1");
    push(&mut written.a, 20, "a2");
    let mut pass = written.pass();
    let output = pass.run();
    read_all(&mut pass, Some(Nanos::new(30)));
    let early = shown_items(&written.captures, output);
    assert_eq!(early, 0, "b may still have an earlier item");
    read_all(&mut pass, Some(LATER));
    assert_eq!(shown_items(&written.captures, output), 2, "b is late: a goes on");
}

#[test]
fn a_single_new_item_is_decoded_though_none_follows() {
    let mut written = Written::new();
    push(&mut written.a, 10, "a1");
    let mut pass = written.pass();
    read_all(&mut pass, Some(LATER));
    assert_eq!(shown_items(&written.captures, pass.run()), 1);
}

#[test]
fn an_item_that_comes_late_repeats_none_and_is_told_as_lost() {
    let mut written = Written::new();
    push(&mut written.a, 10, "a1");
    push(&mut written.a, 30, "a3");
    push(&mut written.a, 30, "a4");
    let mut pass = written.pass();
    let output = pass.run();
    read_all(&mut pass, Some(LATER));
    push(&mut written.a, 20, "a2");
    push(&mut written.a, 30, "a5");
    read_all(&mut pass, Some(LATER));
    push(&mut written.a, 40, "a6");
    let (captures, ..) = written.close();
    read_all(&mut pass, None);
    pass.finish().expect("it ends");
    let mut texts = texts(&captures, output);
    texts.sort();
    assert_eq!(texts, ["a1", "a3", "a4", "a5", "a6", "gap"], "a2 came after a4 was fed");
}

#[test]
fn an_item_too_late_for_its_track_is_told_as_lost() {
    let mut written = Written::new();
    for at in 0..500 {
        push(&mut written.a, 100 + at, "a");
    }
    let mut pass = written.pass();
    let output = pass.run();
    read_all(&mut pass, Some(LATER));
    push(&mut written.a, 1, "late");
    push(&mut written.a, 1_000, "end");
    read_all(&mut pass, Some(LATER));
    pass.finish().expect("it ends");
    let texts = texts(&written.captures, output);
    let told = |what: &str| texts.iter().filter(|text| *text == what).count();
    assert_eq!((told("a"), told("gap"), told("late"), told("end")), (500, 1, 0, 1));
}

#[test]
fn an_item_that_came_late_is_read_in_its_place_where_the_pass_is_not_past_it() {
    let mut written = LateTrack::of_texts();
    let mut pass = Pass::begin(&written.captures, &recipe(), (written.run, &[written.track]), 2).expect("it begins");
    let live = pass.run();
    read_all(&mut pass, Some(LATER));
    written.push_late(15, b"behind");
    written.push(50, b"e");
    let stepped = read_all(&mut pass, Some(LATER));
    assert_eq!(stepped.read.get(), 6, "the one behind is passed over");
    pass.finish().expect("it ends");
    let closed = written.close();
    let mut told = texts(&closed.captures, live);
    told.sort();
    assert_eq!(told, ["a", "b", "c", "d", "e", "gap"]);

    let mut pass = Pass::begin(&closed.captures, &recipe(), (closed.run, &[closed.track]), 3).expect("it begins");
    let again = pass.run();
    read_all(&mut pass, None);
    pass.finish().expect("it ends");
    assert_eq!(texts(&closed.captures, again), ["a", "behind", "b", "c", "d", "e"]);
}

/// How many items the output `run`, still written, holds.
fn shown_items(captures: &Captures, run: RunId) -> u64 {
    let described = captures.store().described(run).expect("the run reads");
    let tracks: Vec<TrackId> = described.tracks.values().map(track_def_id).collect();
    items_held(captures, run, &tracks).expect("it reads").expect("it is written").get()
}

#[test]
fn a_run_that_ended_is_read_to_its_end() {
    let mut written = Written::new();
    push(&mut written.a, 10, "a1");
    let mut pass = written.pass();
    let output = pass.run();
    read_all(&mut pass, Some(LATER));
    push(&mut written.b, 20, "b1");
    let (captures, ..) = written.close();
    read_all(&mut pass, None);
    pass.finish().expect("it ends");
    assert_eq!(texts(&captures, output), ["a1", "b1"]);
}

#[test]
fn a_source_is_found_by_its_device_and_path() {
    let written = Written::new();
    let run = written.run();
    assert_eq!(sources_of(&written.captures, run).expect("it reads").len(), 2);
    let ports = &*JOINER.about.inputs;
    let found = find_inputs(&written.captures, run, (ports, &[source("b"), source("a")])).expect("it reads");
    let swapped: Vec<TrackId> = written.tracks.iter().rev().copied().collect();
    assert_eq!(found, Some(swapped), "in the order of the inputs");
    let missing = find_inputs(&written.captures, run, (ports, &[source("a"), source("c")])).expect("it reads");
    assert_eq!(missing, None);
}

#[test]
fn a_track_of_other_items_is_refused() {
    let written = Written::new();
    let ports = [Port::linked("calls", ItemType::linked("sw_items", "I2cCall"))];
    let refused = find_inputs(&written.captures, written.run(), (&ports, &[source("a")]));
    assert!(matches!(refused, Err(DecodeError::WrongItems { ref port }) if port == "calls"), "{refused:?}");
}

#[test]
fn parameters_it_does_not_take_are_refused_before_it_starts() {
    let wrong = Recipe { params: vec![1], ..recipe() };
    assert!(matches!(wrong.check(), Err(DecodeError::Engine(_))));
    assert!(recipe().check().is_ok());
}

/// The items at `ticks` on both tracks of a run of its own in `captures`, decoded to the end into another; both runs told by
/// `nonce` and the next.
fn decoded(captures: &Captures, nonce: u64, ticks: &[i64]) -> (RunId, RunId) {
    let mut capture = captures.begin(nonce).expect("a run");
    let (first, mut a) = track(&mut capture, "a");
    let (second, b) = track(&mut capture, "b");
    for at in ticks {
        push(&mut a, *at, "a");
    }
    let run = capture.id();
    drop((a, b));
    capture.close().expect("the run closes");
    (run, decoded_again(captures, nonce + 1, (run, &[first, second])))
}

fn decoded_again(captures: &Captures, nonce: u64, of: (RunId, &[TrackId])) -> RunId {
    let mut pass = Pass::begin(captures, &recipe(), of, nonce).expect("it begins");
    let output = pass.run();
    read_all(&mut pass, None);
    pass.finish().expect("it ends");
    output
}

#[test]
fn a_new_pass_takes_the_place_of_the_same_items_alone() {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let (run, old) = decoded(&captures, 1, &[10, 20]);
    let (_, elsewhere) = decoded(&captures, 3, &[15, 18]);
    let described = captures.store().described(run).expect("the run reads");
    let mut tracks: Vec<_> = described.tracks.values().map(|def| (def.label.clone(), track_def_id(def))).collect();
    tracks.sort();
    let tracks: Vec<TrackId> = tracks.into_iter().map(|(_, track)| track).collect();
    let new = decoded_again(&captures, 5, (run, &tracks));

    let left = sw_decode::left_of(&captures, &recipe(), (new, &[])).expect("all read");
    assert_eq!(
        (left.replaced, left.others),
        (vec![old], vec![elsewhere]),
        "one that lies within the span is of other items"
    );
    let own = sw_decode::left_of(&captures, &recipe(), (new, &[old, elsewhere])).expect("all read");
    assert_eq!(own, sw_decode::Left::default(), "its own are not left over");
    let other = Recipe { name: "decoder-2".to_owned(), ..recipe() };
    let left = sw_decode::left_of(&captures, &other, (new, &[])).expect("all read");
    assert_eq!(left, sw_decode::Left::default(), "another decoder's stay out of it");
}

#[test]
fn a_pass_over_another_span_takes_no_place() {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let (_, long) = decoded(&captures, 1, &[10, 20]);
    let (_, short) = decoded(&captures, 3, &[10, 12]);
    for (new, old) in [(short, long), (long, short)] {
        let left = sw_decode::left_of(&captures, &recipe(), (new, &[])).expect("all read");
        assert_eq!((left.replaced, left.others), (vec![], vec![old]), "both begin at the same tick");
    }
}
