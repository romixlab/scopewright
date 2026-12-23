//! A decoder over a recording: the chunks of a UART in a store, its items on a track of their own.

use std::sync::Arc;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Captures, DEVICE_DIMENSION, EventsTrack, RunId, SessionClock, Tick, TrackHints};
use sw_decode::{ANSWER_MAX, DecodeError, Host, Pass, Place, Recipe};
use sw_items::script::{FieldValueOwned, ScriptItemOwned, Verdict};
use sw_script::{Language, Limits, Steps};
use sw_script_rhai::Rhai;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen, SerializeShrinkWrapOwned as _};
use ww_uart::RxChunkOwned;

/// The decoder of the plan: sentences of a GPS receiver with their checksum.
const GPS: &str = r##"
fn start() { this.rest = blob(); }

fn feed(chunk, out) {
    this.rest += chunk.data;
    for line in this.rest.take_lines() {
        let from = line.index_of("$");
        let cut = line.index_of("*");
        if from < 0 || cut < from { continue; }
        let body = line.sub_string(from + 1, cut - from - 1);
        let fields = body.split(",");
        let sum = parse_int(line.sub_string(cut + 1, 2), 16);
        out.put(chunk, fields[0], #{ fields: fields.len(), ok: sum == xor(body) });
    }
}
"##;

/// The items `text` makes of `chunks`, one each 10 ns, and the error that ended it.
fn decode(text: &str, limits: &Limits, chunks: &[&[u8]]) -> (Vec<ScriptItemOwned>, Option<DecodeError>) {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let shape = EventsTrack {
        label: "rx",
        dimensions: &[(DEVICE_DIMENSION, "pw0")],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "RxChunk",
        item_wire: sw_items::WIRE,
        spans: false,
    };
    let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    for (at, bytes) in (1_i64..).map(|index| Tick(index * 10)).zip(chunks) {
        let chunk = RxChunkOwned {
            end: None,
            flags: None,
            bytes: MaxLen::new(bytes.to_vec()).expect("a chunk"),
        };
        writer.push(at, at, 0, &chunk.to_ww_bytes_owned().expect("it encodes")).expect("written");
    }
    drop(writer);
    let run = capture.id();
    capture.close().expect("the run closes");

    let recipe = Recipe {
        kind: Arc::new(Rhai.decoder("gps", text, limits).expect("it compiles")),
        params: Vec::new(),
        host: Arc::new(Host::new(Place::App, ANSWER_MAX)),
        name: "script-1".to_owned(),
    };
    let mut pass = Pass::begin(&captures, &recipe, (run, &[track]), 2).expect("it begins");
    let output = pass.run();
    let error = loop {
        match pass.step(None) {
            Ok(stepped) if stepped.all => break None,
            Ok(_) => {}
            Err(error) => break Some(error),
        }
    };
    pass.finish().expect("its tracks close");
    (items(&captures, output), error)
}

/// The items on the track of the closed run `run`.
fn items(captures: &Captures, run: RunId) -> Vec<ScriptItemOwned> {
    let described = captures.store().described(run).expect("the run reads");
    let track = described.tracks.values().map(track_def_id).next().expect("it has a track");
    let held = captures.store().read_run(run).expect("the run reads");
    let reads = held.chain_of(track).event_reads(track).expect("the track reads");
    let payloads = reads.iter_items(0..reads.end_ordinal()).map(|item| item.expect("it reads").payload);
    payloads
        .map(|payload| ScriptItemOwned::from_ww_bytes_owned(&payload).expect("a script's item"))
        .collect()
}

#[test]
fn sentences_cut_over_chunks_become_items() {
    let chunks: [&[u8]; 3] = [b"noise\r\n$GPGLL,1,2", b"*51\r\n$GPRMC,A*00\r\n$GP", b"no end"];
    let (items, error) = decode(GPS, &Limits::default(), &chunks);
    assert!(error.is_none(), "{error:?}");
    let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, ["GPGLL", "GPRMC"]);
    let sum = b"GPGLL,1,2".iter().fold(0, |sum, byte| sum ^ byte);
    let first = if sum == 0x51 { Verdict::Ok } else { Verdict::Bad };
    assert_eq!((items[0].verdict, items[1].verdict), (first, Verdict::Bad));
    assert!(matches!(items[0].values[0].value, FieldValueOwned::Integer { value: 3, .. }), "{items:?}");
}

#[test]
fn an_error_keeps_the_items_before_it_and_says_its_line() {
    let text = "fn feed(chunk, out) {\n    out.put(chunk, \"item\", #{});\n    if chunk.data.len() == 2 { throw \"two bytes\"; }\n}";
    let (items, error) = decode(text, &Limits::default(), &[b"a", b"bb", b"c"]);
    assert_eq!(items.len(), 2, "nothing after the error");
    let error = error.expect("it stopped").to_string();
    assert!(error.contains("two bytes") && error.contains('3'), "{error}");
}

#[test]
fn an_endless_feed_ends_at_its_steps() {
    let limits = Limits { steps_max: Steps::new(100_000), ..Limits::default() };
    let (items, error) = decode("fn feed(chunk, out) { loop { } }", &limits, &[b"a"]);
    assert!(items.is_empty());
    assert!(error.expect("it stopped").to_string().contains("steps"));
}

#[test]
fn a_text_that_is_no_decoder_is_refused() {
    for text in ["fn fed(chunk, out) { }", "fn feed(chunk out) { }"] {
        Rhai.decoder("wrong", text, &Limits::default()).expect_err(text);
    }
}
