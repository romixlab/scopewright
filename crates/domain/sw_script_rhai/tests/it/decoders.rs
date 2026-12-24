//! A decoder over a recording: the chunks of a UART in a store, its items on a track of their own.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Captures, DEVICE_DIMENSION, EventsTrack, RunId, SessionClock, Tick, TrackHints};
use sw_decode::{ANSWER_MAX, DecodeError, DecoderKind, Host, Pass, Place, Recipe};
use sw_items::i2c::{I2C_CALL_PATH, I2cCallOwned};
use sw_items::script::{FieldValueOwned, ScriptItemOwned, Verdict};
use sw_script::{Go, Language, Limits, Steps};
use sw_script_rhai::Rhai;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::Nanos;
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

/// The decoder `text`, which nobody stops.
fn kind(text: &str, limits: &Limits) -> DecoderKind {
    Rhai.decoder("gps", text, limits, Arc::new(|| Go::On)).expect("it compiles")
}

/// The items `text` makes of `chunks`, one each 10 ns, and the error that ended it.
fn decode(text: &str, limits: &Limits, chunks: &[&[u8]]) -> (Vec<ScriptItemOwned>, Option<DecodeError>) {
    let chunk = |bytes: &&[u8]| {
        let bytes = MaxLen::new(bytes.to_vec()).expect("a chunk");
        RxChunkOwned { end: None, flags: None, bytes }.to_ww_bytes_owned().expect("it encodes")
    };
    let payloads: Vec<_> = chunks.iter().map(chunk).collect();
    decode_with(kind(text, limits), "RxChunk", &payloads)
}

/// The items `kind` makes of `payloads`, items of the type `path`, one each 10 ns, and the error that ended it.
fn decode_with(kind: DecoderKind, path: &str, payloads: &[Vec<u8>]) -> (Vec<ScriptItemOwned>, Option<DecodeError>) {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let shape = EventsTrack {
        label: "rx",
        dimensions: &[(DEVICE_DIMENSION, "pw0")],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: path,
        item_wire: sw_items::WIRE,
        spans: false,
    };
    let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    for (at, payload) in (1_i64..).map(|index| Tick(index * 10)).zip(payloads) {
        writer.push(at, at, 0, payload).expect("written");
    }
    drop(writer);
    let run = capture.id();
    capture.close().expect("the run closes");

    let recipe = Recipe {
        kind: Arc::new(kind),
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
    let error = error.expect("it stopped").to_string();
    assert!(error.contains("one item took too long"), "{error}");
}

#[test]
fn a_batch_of_items_that_each_make_the_most_is_decoded_whole() {
    let text = "fn feed(chunk, out) { for index in 0..10_000 { out.put(chunk, \"item\", #{}); } }";
    let (items, error) = decode(text, &Limits::default(), &[b"a"; 7].map(|chunk| chunk.as_slice()));
    assert!(error.is_none(), "{error:?}");
    assert_eq!(items.len(), 70_000);
}

#[test]
fn an_item_that_is_refused_costs_the_steps_of_its_values() {
    let text = "fn feed(chunk, out) {
    let big = #{};
    for i in 0..1_000 { big[`k${i}`] = i; }
    loop {
        try { out.put(chunk, \"big\", big); } catch { }
        out.put(chunk, \"tried\", #{});
    }
}";
    let limits = Limits { steps_max: Steps::new(200_000), ..Limits::default() };
    let (items, error) = decode(text, &limits, &[b"a"]);
    let error = error.expect("it stopped").to_string();
    assert!(error.contains("one item took too long"), "{error}");
    assert!(!items.is_empty() && items.len() <= 200, "each try takes 1,000 steps or more: {}", items.len());
}

#[test]
fn the_bytes_put_for_one_item_have_a_most() {
    let text = "fn feed(chunk, out) {
    let bytes = blob(1_000);
    for i in 0..5_000 { out.put(chunk, \"item\", #{ bytes: bytes }); }
}";
    let (items, error) = decode(text, &Limits::default(), &[b"a", b"b"]);
    let error = error.expect("it stopped").to_string();
    assert!(error.contains("at most 4194304 bytes"), "{error}");
    assert!((4_000..4_195).contains(&items.len()), "what fits stays: {}", items.len());
}

#[test]
fn a_list_nested_deep_in_a_feed_ends_nothing_but_itself() {
    let text = "fn feed(chunk, out) {
    let list = [];
    for i in 0..10_000 { list = [list]; }
    out.put(chunk, \"item\", #{});
}";
    let (items, error) = decode(text, &Limits::default(), &[b"a"]);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(items.len(), 1);
}

/// Limits with 10 MB for all a script holds.
fn small() -> Limits {
    Limits { memory_max: ww_si::Count::new(10_000_000), ..Limits::default() }
}

#[test]
fn the_variables_of_a_feed_end_at_the_memory_of_all() {
    let lists: String = (0..20).map(|nth| format!("let v{nth} = []; v{nth}.pad(90_000, 1); ")).collect();
    let text = format!("fn feed(chunk, out) {{ out.put(chunk, \"item\", #{{}}); {lists} v0.len(); }}");
    let (items, error) = decode(&text, &small(), &[b"a", b"b"]);
    assert_eq!(items.len(), 1, "what it put before stays");
    let error = format!("{:?}", error.expect("twenty lists do not fit"));
    assert!(error.contains("together"), "it is the memory: {error}");
}

#[test]
fn what_a_decoder_keeps_ends_at_the_memory_of_all() {
    let text = r#"
fn start() { this.count = 0; }
fn feed(chunk, out) {
    out.put(chunk, "item", #{});
    let list = [];
    list.pad(90_000, 1);
    this[`list ${this.count}`] = list;
    this.count += 1;
}"#;
    let limits = Limits { list_max: ww_si::Count::new(1_000_000), ..small() };
    let (items, error) = decode(text, &limits, &[b"a"; 10].map(|chunk| chunk.as_slice()));
    assert_eq!(items.len(), 4, "three lists are 8.7 MB, the fourth is too much");
    let error = format!("{:?}", error.expect("it keeps too much"));
    assert!(error.contains("together"), "it is the memory: {error}");
}

#[test]
fn a_stop_ends_an_endless_feed() {
    let asked = Arc::new(AtomicU32::new(0));
    let looks = Arc::clone(&asked);
    // the first look is the one before the call
    let go = Arc::new(move || {
        if looks.fetch_add(1, Ordering::Relaxed) < 3 {
            Go::On
        } else {
            Go::End
        }
    });
    let endless = Rhai.decoder("endless", "fn feed(chunk, out) { out.put(chunk, \"seen\", #{}); loop { } }", &Limits::default(), go);
    let chunk = RxChunkOwned {
        end: None,
        flags: None,
        bytes: MaxLen::new(vec![1]).expect("a chunk"),
    };
    let payload = chunk.to_ww_bytes_owned().expect("it encodes");
    let (items, error) = decode_with(endless.expect("it compiles"), "RxChunk", &[payload]);
    assert!(error.expect("it stopped").to_string().contains("stopped"));
    assert_eq!(items.len(), 1, "what it put before the stop stays");
    assert_eq!(asked.load(Ordering::Relaxed), 4, "it ended at the look that said so");
}

#[test]
fn items_out_of_time_or_beyond_the_most_end_it() {
    let backwards = "fn start() { this.first = (); }
fn feed(chunk, out) {
    if this.first == () { this.first = chunk; return; }
    out.put(chunk, \"new\", #{});
    out.put(this.first, \"old\", #{});
}";
    let (items, error) = decode(backwards, &Limits::default(), &[b"a", b"b"]);
    assert_eq!(items.len(), 1, "the one in time");
    let error = error.expect("it stopped").to_string();
    assert!(error.contains("order of time"), "{error}");
    let flood = "fn feed(chunk, out) { for index in 0..10001 { out.put(chunk, \"item\", #{}); } }";
    let (_, error) = decode(flood, &Limits::default(), &[b"a"]);
    let error = error.expect("it stopped").to_string();
    assert!(error.contains("at most 10000 items"), "{error}");
}

#[test]
fn a_script_reads_the_transfers_of_an_i2c_bus() {
    let text = "// scopewright 45, reads i2c
fn feed(chunk, out) {
    let way = if chunk.read { \"read\" } else { \"write\" };
    out.put(chunk, way, #{ chip: chunk.address, first: chunk.data[0], ok: chunk.ack });
}";
    let call = I2cCallOwned {
        start: Nanos::new(10),
        end: Nanos::new(12),
        addr: ww_i2c::I2cAddress::seven(0x68).expect("7 bits"),
        parts: MaxLen::new(vec![
            sw_items::i2c::I2cPartOwned::Write { data: MaxLen::new(vec![0x75]).expect("a byte") },
            sw_items::i2c::I2cPartOwned::Read {
                len: ww_si::Bytes::new(1),
                data: MaxLen::new(vec![0x71]).expect("a byte"),
            },
        ])
        .expect("two parts"),
        outcome: sw_items::i2c::I2cOutcomeOwned::Done,
    };
    let payload = call.to_ww_bytes_owned().expect("it encodes");
    let (items, error) = decode_with(kind(text, &Limits::default()), I2C_CALL_PATH, &[payload]);
    assert!(error.is_none(), "{error:?}");
    let titles: Vec<_> = items.iter().map(|item| (item.title.as_str(), item.verdict)).collect();
    assert_eq!(titles, [("write", Verdict::Ok), ("read", Verdict::Ok)]);
    let first = |item: &ScriptItemOwned| match item.values.iter().find(|field| field.name.as_str() == "first") {
        Some(field) => field.value.clone(),
        None => panic!("no `first` in {item:?}"),
    };
    assert!(matches!(first(&items[0]), FieldValueOwned::Integer { value: 0x75, .. }), "{items:?}");
    assert!(matches!(first(&items[1]), FieldValueOwned::Integer { value: 0x71, .. }), "{items:?}");
}

#[test]
fn a_text_that_is_no_decoder_is_refused() {
    for text in ["fn fed(chunk, out) { }", "fn feed(chunk out) { }"] {
        Rhai.decoder("wrong", text, &Limits::default(), Arc::new(|| Go::On)).expect_err(text);
    }
}

/// Ten seconds of a GPS receiver's text at 100,000 bytes each second, in chunks of 100 bytes.
fn ten_seconds_of_gps() -> Vec<Vec<u8>> {
    const BYTES: usize = 1_000_000;
    let mut text = Vec::with_capacity(BYTES + 100);
    let mut second = 0_u32;
    while text.len() < BYTES {
        let body = format!("GPGGA,{second:06},4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,");
        let sum = body.bytes().fold(0, |sum, byte| sum ^ byte);
        text.extend_from_slice(format!("${body}*{sum:02X}\r\n").as_bytes());
        second += 1;
    }
    text.chunks(100).map(<[u8]>::to_vec).collect()
}

#[test]
#[ignore = "measures time, so a busy PC can fail it: run it alone, in a release build"]
fn the_gps_decoder_keeps_up_with_100_000_bytes_each_second() {
    let text = ten_seconds_of_gps();
    let chunks: Vec<&[u8]> = text.iter().map(Vec::as_slice).collect();
    let begun = std::time::Instant::now();
    let (items, error) = decode(GPS, &Limits::default(), &chunks);
    let took = begun.elapsed();
    assert!(error.is_none(), "{error:?}");
    assert!(
        items.len() > 10_000 && items.iter().all(|item| item.verdict == Verdict::Ok),
        "each sentence is right"
    );
    assert!(took < std::time::Duration::from_secs(10), "ten seconds of text took {took:?}");
}
