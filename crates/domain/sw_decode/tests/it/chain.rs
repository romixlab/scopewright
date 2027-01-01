//! A decoder that reads what another decoder wrote (DEC-11): its items while they are written, and the breaks in the input of
//! the first, over which the second joins nothing.

use crate::{LATER, TEXT, Written, make, push, read_all, recipe, shown_items, texts};
use std::sync::Arc;
use sw_capture::{Captures, EventsTrack, RunId, Tick, TickSpan, TrackHints, TrackId};
use sw_decode::{DECODER_DIMENSION, DecodeError, OUTPUT_DIMENSION, Pass, Recipe, Source, find_inputs, sources_of};
use sw_decode_api::{About, DecoderKind, Port, no_params};
use sw_session_clock::SessionClock;
use ww_si::Nanos;

static INPUTS: [Port; 1] = [Port::linked("joined", TEXT)];

/// The second decoder of a chain: it writes each item it is fed onto `joined`, and a gap as `gap`.
fn second() -> Recipe {
    // it reads `joined` of the first and has an output of that name too
    let about = About::linked(("second", "Second"), "Writes the items of one track again.", (&INPUTS, &INPUTS));
    Recipe {
        kind: Arc::new(DecoderKind::linked(about, no_params, make)),
        name: "decoder-2".to_owned(),
        ..recipe()
    }
}

/// The track of the first decoder in its run `run`, found as the source it is.
fn joined(captures: &Captures, run: RunId) -> TrackId {
    let source = Source { role: "decoder-1".to_owned(), path: "joined".to_owned() };
    assert_eq!(sources_of(captures, run).expect("it reads"), [source.clone()]);
    let found = find_inputs(captures, run, (&INPUTS, &[source])).expect("it holds text");
    found.expect("it is there").remove(0)
}

/// What `written` becomes: the run of the first decoder, its gaps in ticks, and what the second makes of it.
fn chained(written: Written) -> (Vec<(i64, i64)>, Vec<String>) {
    let (captures, run, tracks) = written.close();
    let mut pass = Pass::begin(&captures, &recipe(), (run, &tracks), 2).expect("it begins");
    let first = pass.run();
    read_all(&mut pass, None);
    pass.finish().expect("it ends");

    let track = joined(&captures, first);
    let mut pass = Pass::begin(&captures, &second(), (first, &[track]), 3).expect("it begins");
    let output = pass.run();
    read_all(&mut pass, None);
    pass.finish().expect("it ends");
    let gaps = captures.store().gaps(first, track);
    (gaps.into_iter().map(ticks).collect(), texts(&captures, output))
}

fn ticks(span: TickSpan) -> (i64, i64) {
    (span.start().0, span.end().0)
}

#[test]
fn whole_items_reach_the_second_as_they_are() {
    let mut written = Written::new();
    for (at, item) in [(10, "a1"), (30, "a2")] {
        push(&mut written.a, at, item);
    }
    assert_eq!(chained(written), (vec![], vec!["a1".to_owned(), "a2".to_owned()]));
}

#[test]
fn a_gap_in_the_input_of_the_first_is_one_for_the_second() {
    let mut written = Written::new();
    push(&mut written.a, 10, "a1");
    written.a.gap(Tick(20)).expect("a gap");
    push(&mut written.a, 30, "a2");
    let (gaps, told) = chained(written);
    assert_eq!(gaps, [(11, 30)], "from the last item before it to the next");
    // the first writes its own `gap`, then the second one more
    assert_eq!(told, ["a1", "gap", "gap", "a2"]);
}

#[test]
fn an_item_the_first_cannot_read_is_a_gap_for_the_second() {
    let mut written = Written::new();
    for (at, item) in [(10, "a1"), (20, "?"), (30, "a3")] {
        push(&mut written.a, at, item);
    }
    let (gaps, told) = chained(written);
    assert_eq!(gaps, [(11, 30)]);
    assert_eq!(told, ["a1", "gap", "a3"]);
}

#[test]
fn an_item_is_read_as_soon_as_the_first_wrote_it() {
    let mut written = Written::new();
    push(&mut written.a, 10, "a1");
    let mut pass = written.pass();
    read_all(&mut pass, Some(LATER));
    let first = pass.run();
    let track = joined(&written.captures, first);
    let mut next = Pass::begin(&written.captures, &second(), (first, &[track]), 3).expect("it begins");
    let soon = Some(Nanos::new(30));
    read_all(&mut next, soon);
    assert_eq!(shown_items(&written.captures, next.run()), 1, "no later item can come before it");

    push(&mut written.a, 20, "a2");
    read_all(&mut next, soon);
    assert_eq!(shown_items(&written.captures, next.run()), 1, "the first did not write it yet");
    read_all(&mut pass, Some(LATER));
    read_all(&mut next, soon);
    assert_eq!(shown_items(&written.captures, next.run()), 2);
}

#[test]
fn the_run_of_the_second_names_what_the_first_read() {
    let written = Written::new();
    // a pass that is dropped gives its run up, so both stay
    let first = written.pass();
    let track = joined(&written.captures, first.run());
    let second = Pass::begin(&written.captures, &second(), (first.run(), &[track]), 3).expect("it begins");
    let record = written.captures.store().run_record(second.run()).expect("its record");
    let read: Vec<RunId> = record.inputs.iter().map(|input| input.run).collect();
    assert_eq!(read, [written.run()], "the run of the first may go before it");
}

#[test]
fn a_value_that_holds_is_no_source_of_messages() {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let shape = EventsTrack {
        label: "Joiner",
        dimensions: &[(DECODER_DIMENSION, "decoder-1"), (OUTPUT_DIMENSION, "again")],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "Text",
        item_wire: sw_items::WIRE,
        spans: false,
    };
    let (_track, _writer) = capture.add_held(&shape, TrackHints::default()).expect("a track");
    let source = Source { role: "decoder-1".to_owned(), path: "again".to_owned() };
    let refused = find_inputs(&captures, capture.id(), (&INPUTS, &[source]));
    assert!(matches!(refused, Err(DecodeError::WrongItems { .. })), "{refused:?}");
}
