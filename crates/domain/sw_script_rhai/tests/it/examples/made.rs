//! The examples that make items: analyses over samples in memory, and decoders over a recording.

use super::{assert_near, at, example, map, text};
use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Captures, DEVICE_DIMENSION, EventsTrack, RunId, Tick, TrackHints};
use sw_decode::{ANSWER_MAX, Host, Pass, Place, Recipe};
use sw_items::i2c::{I2C_CALL_PATH, I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use sw_items::script::{FieldValueOwned, ScriptItemOwned, Verdict};
use sw_script::{FakeSamples, Go, Language, Limits, MadeData, MadeTrack, Samples, Value};
use sw_script_rhai::Rhai;
use sw_session_clock::SessionClock;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen, SerializeShrinkWrapOwned as _};
use ww_i2c::I2cAddress;
use ww_si::{Bytes, Nanos};
use ww_uart::RxChunkOwned;

// ---- analyses ----

/// Runs the example `name` over one sample of `unit` each millisecond, `value` of its time up to `end` ms.
fn analysed(name: &str, unit: &str, end: i64, settings: &Value, value: impl Fn(i64) -> f64) -> Vec<MadeTrack> {
    let samples: Arc<dyn Samples> = Arc::new(FakeSamples {
        unit: unit.to_owned(),
        samples: (0..=end).map(|ms| (at(ms), value(ms))).collect(),
    });
    let ran = Rhai.analyse(&example(name), &samples, settings, &Limits::default(), Arc::new(|| Go::On));
    ran.unwrap_or_else(|fault| panic!("{name}: {fault:?}"))
}

/// The unit, the times and the values of the only track, a series.
#[track_caller]
fn series(tracks: &[MadeTrack]) -> (&str, Vec<SessionTime>, Vec<f64>) {
    let [MadeTrack { data: MadeData::Series { unit, points, .. }, .. }] = tracks else {
        panic!("one series: {tracks:?}")
    };
    let (times, values) = points.iter().copied().unzip();
    (unit, times, values)
}

/// The items of the only track, each with its span.
#[track_caller]
fn items(tracks: &[MadeTrack]) -> &[((SessionTime, SessionTime), ScriptItemOwned)] {
    let [MadeTrack { data: MadeData::Items(items), .. }] = tracks else {
        panic!("one track of items: {tracks:?}")
    };
    items
}

/// A signal that is high from 10 ms to 35 ms of each 100 ms.
fn pwm(ms: i64) -> f64 {
    if (10..35).contains(&(ms % 100)) { 3.3 } else { 0.0 }
}

#[test]
fn the_mean_of_each_second_is_a_value() {
    let tracks = analysed("mean_per_second", "V", 2_500, &map([]), |ms| if ms < 1_000 { 1.0 } else { 3.0 });
    let (unit, times, values) = series(&tracks);
    assert_eq!((unit, times), ("V", vec![at(0), at(1_000), at(2_000)]), "one at the start of each second");
    assert_near(values, &[1.0, 3.0, 3.0]);
    let MadeData::Series { spread, .. } = &tracks[0].data else {
        panic!("a series")
    };
    assert!(
        spread.len() == 3 && spread.iter().all(|spread| spread.deviation.abs() < 1e-9),
        "each is level: {spread:?}"
    );
}

#[test]
fn the_time_between_edges_is_a_value() {
    let tracks = analysed("edge_times", "V", 350, &map([("level", text("1.65 V"))]), pwm);
    let (unit, times, values) = series(&tracks);
    assert_eq!((unit, times), ("s", vec![at(10), at(110), at(210)]), "one at the start of each period");
    assert_near(values, &[0.1, 0.1, 0.1]);
}

#[test]
fn the_duty_cycle_is_the_high_part_of_a_period() {
    let tracks = analysed("duty_cycle", "V", 350, &map([("level", text("1.65 V"))]), pwm);
    let (unit, times, values) = series(&tracks);
    assert_eq!((unit, times), ("%", vec![at(10), at(110), at(210)]), "one at the start of each period");
    assert_near(values, &[25.0, 25.0, 25.0]);
}

/// A signal that crosses its level each millisecond: more crossings in 6 s than one call of `edges` gives.
fn fast(ms: i64) -> f64 {
    if ms % 2 == 1 { 3.3 } else { 0.0 }
}

#[test]
fn a_fast_signal_loses_no_edge() {
    let settings = map([("level", text("1.65 V"))]);
    let tracks = analysed("edge_times", "V", 6_000, &settings, fast);
    let (_, times, values) = series(&tracks);
    assert_eq!((times.len(), times[0], times[2_998]), (2_999, at(1), at(5_997)), "a value for each period");
    assert_near(values, &[0.002; 2_999]);

    let tracks = analysed("duty_cycle", "V", 6_000, &settings, fast);
    assert_near(series(&tracks).2, &[50.0; 2_999]);

    let settings = map([("limit", text("1.65 V")), ("longest", text("10 ms"))]);
    let tracks = analysed("dips", "V", 6_000, &settings, fast);
    assert_eq!(items(&tracks).len(), 3_001, "one at each even millisecond");
}

/// A signal of 100,000 periods a second has 20,000 crossings in the first step of 100 ms.
#[test]
fn a_duty_cycle_of_a_very_fast_signal_is_read_in_shorter_steps() {
    let at = |half: i64| SessionTime::new(Nanos::new(half * 5_000));
    let samples = (0..30_000).map(|half| (at(half), fast(half))).collect();
    let input: Arc<dyn Samples> = Arc::new(FakeSamples { unit: "V".to_owned(), samples });
    let settings = map([("level", text("1.65 V"))]);
    let tracks = Rhai
        .analyse(&example("duty_cycle"), &input, &settings, &Limits::default(), Arc::new(|| Go::On))
        .expect("it reads shorter steps");
    let (_, times, values) = series(&tracks);
    assert_eq!((times.len(), times[0]), (14_999, at(1)), "a value for each period");
    assert_near(values, &[50.0; 14_999]);
}

#[test]
fn power_is_the_current_times_the_voltage_of_the_settings() {
    let settings = map([("voltage", text("5 V")), ("every", text("100 ms"))]);
    let tracks = analysed("power", "A", 300, &settings, |ms| if ms < 100 { 0.5 } else { 1.0 });
    let (unit, times, values) = series(&tracks);
    assert_eq!((unit, times), ("W", vec![at(0), at(100), at(200)]), "one for each step");
    assert_near(values, &[2.5, 5.0, 5.0]);

    let volts: Arc<dyn Samples> = Arc::new(FakeSamples { unit: "V".to_owned(), samples: vec![(at(0), 5.0)] });
    let ran = Rhai.analyse(&example("power"), &volts, &settings, &Limits::default(), Arc::new(|| Go::On));
    let fault = ran.expect_err("a voltage is no current");
    assert!(fault.message.contains("needs a current"), "{fault:?}");
}

#[test]
fn a_power_step_that_does_not_go_on_is_refused() {
    for every in ["0 s", "-1 s"] {
        let settings = map([("voltage", text("5 V")), ("every", text(every))]);
        let amps: Arc<dyn Samples> = Arc::new(FakeSamples { unit: "A".to_owned(), samples: vec![(at(0), 1.0), (at(1), 1.0)] });
        let ran = Rhai.analyse(&example("power"), &amps, &settings, &Limits::default(), Arc::new(|| Go::On));
        let fault = ran.expect_err("it would never end");
        assert!(fault.message.contains("above 0 s"), "{every}: {fault:?}");
    }
}

#[test]
fn a_dip_is_an_item_and_a_long_one_is_bad() {
    let supply = |ms: i64| match ms {
        100..105 => 4.5,
        200..220 => 4.25,
        _ => 5.0,
    };
    let settings = map([("limit", text("4.75 V")), ("longest", text("10 ms"))]);
    let tracks = analysed("dips", "V", 300, &settings, supply);
    let dips = items(&tracks);
    let spans: Vec<_> = dips.iter().map(|(span, item)| (*span, item.verdict)).collect();
    let expected = [((at(100), at(105)), Verdict::Ok), ((at(200), at(220)), Verdict::Bad)];
    assert_eq!(spans, expected, "from the fall to the rise");
    assert_near(dips.iter().map(|(_, item)| number(item, "lowest", "V")), &[4.5, 4.25]);
    assert_near(dips.iter().map(|(_, item)| number(item, "lasted", "s")), &[0.005, 0.02]);
}

#[test]
fn a_dip_at_the_start_or_the_end_counts() {
    let settings = map([("limit", text("4.75 V")), ("longest", text("10 ms"))]);
    let spans = |supply: fn(i64) -> f64| -> Vec<_> {
        let tracks = analysed("dips", "V", 300, &settings, supply);
        items(&tracks).iter().map(|(span, item)| (*span, item.verdict)).collect()
    };
    let both = spans(|ms| if (5..200).contains(&ms) { 5.0 } else { 0.0 });
    let expected = [((at(0), at(5)), Verdict::Ok), ((at(200), at(300)), Verdict::Bad)];
    assert_eq!(both, expected, "under way at the start, and one that stays");
    assert_eq!(spans(|_| 0.0), [((at(0), at(300)), Verdict::Bad)], "never on");
    assert!(spans(|_| 5.0).is_empty(), "never off");
}

// ---- decoders ----

/// The value `name` of `item`.
#[track_caller]
fn value<'i>(item: &'i ScriptItemOwned, name: &str) -> &'i FieldValueOwned {
    let found = item.values.iter().find(|field| field.name.as_str() == name);
    &found.unwrap_or_else(|| panic!("no `{name}` in {item:?}")).value
}

/// The number `name` of `item`, which is in `unit`.
#[track_caller]
fn number(item: &ScriptItemOwned, name: &str, unit: &str) -> f64 {
    match value(item, name) {
        FieldValueOwned::Number { value, unit: own } if own.as_str() == unit => *value,
        other => panic!("`{name}` in {unit}: {other:?}"),
    }
}

/// The whole number `name` of `item`.
#[track_caller]
fn integer(item: &ScriptItemOwned, name: &str) -> i64 {
    match value(item, name) {
        FieldValueOwned::Integer { value, .. } => *value,
        other => panic!("`{name}` is a whole number: {other:?}"),
    }
}

/// The items the example `name` makes of `payloads`, items of the type `path`, one each 10 ns; an empty one is a gap.
fn decoded(name: &str, path: &str, payloads: &[Vec<u8>]) -> Vec<ScriptItemOwned> {
    timed(name, path, payloads).into_iter().map(|(_, item)| item).collect()
}

/// The same, each with its span: the first payload is at tick 10, each later one 10 ticks after it.
fn timed(name: &str, path: &str, payloads: &[Vec<u8>]) -> Vec<((i64, i64), ScriptItemOwned)> {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let shape = EventsTrack {
        label: "in",
        dimensions: &[(DEVICE_DIMENSION, "pw0")],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: path,
        item_wire: sw_items::WIRE,
        spans: false,
    };
    let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    for (at, payload) in (1_i64..).map(|index| Tick(index * 10)).zip(payloads) {
        if payload.is_empty() {
            writer.gap(at).expect("a gap");
        } else {
            writer.push(at, at, 0, payload).expect("written");
        }
    }
    drop(writer);
    let run = capture.id();
    capture.close().expect("the run closes");

    let kind = Rhai.decoder(name, &example(name), &Limits::default(), Arc::new(|| Go::On));
    let recipe = Recipe {
        kind: Arc::new(kind.expect("it compiles")),
        params: Vec::new(),
        wires: Vec::new(),
        host: Arc::new(Host::new(Place::App, ANSWER_MAX)),
        name: name.to_owned(),
    };
    let mut pass = Pass::begin(&captures, &recipe, (run, &[track]), 2).expect("it begins");
    let output = pass.run();
    while !pass.step(None).unwrap_or_else(|error| panic!("{name} decodes: {error}")).all {}
    pass.finish().expect("its tracks close");
    items_of(&captures, output)
}

/// The items on the only track of the run `run`, each with its span.
fn items_of(captures: &Captures, run: RunId) -> Vec<((i64, i64), ScriptItemOwned)> {
    let described = captures.store().described(run).expect("the run reads");
    let track = described.tracks.values().map(track_def_id).next().expect("it has a track");
    let held = captures.store().read_run(run).expect("the run reads");
    let reads = held.chain_of(track).event_reads(track).expect("the track reads");
    let read = reads.iter_items(0..reads.end_ordinal()).map(|item| item.expect("it reads"));
    read.map(|item| {
        (
            (item.start, item.end),
            ScriptItemOwned::from_ww_bytes_owned(&item.payload).expect("a script's item"),
        )
    })
    .collect()
}

/// The items the example `name` makes of the `chunks` of a UART; an empty one is a gap.
fn of_uart(name: &str, chunks: &[&[u8]]) -> Vec<ScriptItemOwned> {
    decoded(name, "RxChunk", &rx_chunks(chunks))
}

/// The payloads of the `chunks` of a UART; that of an empty one is empty.
fn rx_chunks(chunks: &[&[u8]]) -> Vec<Vec<u8>> {
    let payload = |bytes: &&[u8]| {
        if bytes.is_empty() {
            return Vec::new();
        }
        let bytes = MaxLen::new(bytes.to_vec()).expect("a chunk");
        RxChunkOwned { end: None, flags: None, bytes }.to_ww_bytes_owned().expect("it encodes")
    };
    chunks.iter().map(payload).collect()
}

/// The title and the verdict of each item.
fn told(items: &[ScriptItemOwned]) -> Vec<(&str, Verdict)> {
    items.iter().map(|item| (item.title.as_str(), item.verdict)).collect()
}

/// A CRC that takes the low bit first, over `bytes`.
fn crc16_modbus(bytes: &[u8]) -> [u8; 2] {
    let bit = |sum: u16| if sum & 1 == 1 { (sum >> 1) ^ 0xA001 } else { sum >> 1 };
    let sum = bytes.iter().fold(0xFFFF, |sum, byte| (0..8).fold(sum ^ u16::from(*byte), |sum, _| bit(sum)));
    sum.to_le_bytes()
}

/// A CRC-8 with the polynomial 0x07, over `bytes`.
fn crc8(bytes: &[u8]) -> u8 {
    let bit = |sum: u8| if sum & 0x80 == 0 { sum << 1 } else { (sum << 1) ^ 0x07 };
    bytes.iter().fold(0, |sum, byte| (0..8).fold(sum ^ byte, |sum, _| bit(sum)))
}

#[test]
fn gps_sentences_have_a_checksum_and_a_height() {
    let items = of_uart(
        "gps",
        &[
            b"noise\r\n$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,54",
            b"5.4,M,46.9,M,,*47\r\n$GPGLL,1,2*ZZ\r\n",
        ],
    );
    assert_eq!(told(&items), [("GPGGA", Verdict::Ok), ("GPGLL", Verdict::Bad)], "a wrong checksum is told");
    assert_eq!(integer(&items[0], "satellites"), 8);
    assert_near([number(&items[0], "height", "m")], &[545.4]);
}

#[test]
fn a_gps_sentence_without_a_number_ends_nothing() {
    let sentence = |satellites: &str, height: &str| {
        let body = format!("GPGGA,123519,4807.038,N,01131.000,E,1,{satellites},0.9,{height},M,46.9,M,,");
        let sum = body.bytes().fold(0_u8, |sum, byte| sum ^ byte);
        format!("${body}*{sum:02X}\r\n")
    };
    let text = [sentence("", "545.4"), sentence("08", "abc"), sentence("09", "12.5")].concat();
    let items = of_uart("gps", &[text.as_bytes()]);
    assert_eq!(told(&items), [("GPGGA", Verdict::Ok); 3], "all three are decoded");
    assert_near([number(&items[0], "height", "m"), number(&items[2], "height", "m")], &[545.4, 12.5]);
    assert_eq!((integer(&items[1], "satellites"), integer(&items[2], "satellites")), (8, 9));
    let has = |item: &ScriptItemOwned, name: &str| item.values.iter().any(|field| field.name.as_str() == name);
    assert!(!has(&items[0], "satellites") && !has(&items[1], "height"), "what is no number is left out");
}

#[test]
fn bytes_without_a_line_end_do_not_end_a_decoder_of_lines() {
    // more than a run of bytes may hold
    let noise = [0x55; 500];
    let mut chunks = vec![noise.as_slice(); 210];
    chunks.push(b"\r\n$GPGLL,1*4D\r\n");
    let gps = of_uart("gps", &chunks);
    assert_eq!(gps.last().map(|item| item.title.as_str()), Some("GPGLL"), "a sentence after it");
    let lines = of_uart("log_lines", &chunks);
    assert_eq!(lines.last().map(|item| item.title.as_str()), Some("$GPGLL,1*4D"), "a line after it");
}

#[test]
fn what_stands_before_a_gap_does_not_join_what_follows() {
    let lines = of_uart("log_lines", &[b"1 INFO up\r\n2 ERR", b"", b"OR in 3\r\n"]);
    let titles: Vec<_> = lines.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, ["1 INFO up", "OR in 3"], "no line of two halves");
}

#[test]
fn modbus_answers_are_cut_by_their_length_and_checked() {
    let with_sum = |body: &[u8]| [body, &crc16_modbus(body)].concat();
    let read = with_sum(&[1, 3, 2, 0x01, 0x2C]);
    let refused = with_sum(&[1, 0x83, 2]);
    let mut broken = with_sum(&[2, 6, 0, 1, 0, 3]);
    broken[5] ^= 1;
    let rest = [&read[4..], refused.as_slice(), broken.as_slice()].concat();
    let items = of_uart("modbus", &[&read[..4], &rest]);
    let expected = [("function 3", Verdict::Ok), ("refused", Verdict::Ok), ("no answer", Verdict::Bad)];
    assert_eq!(told(&items), expected, "two answers, the first over two chunks, and one with a wrong checksum");
    assert_eq!((integer(&items[0], "device"), integer(&items[0], "first")), (1, 300));
    assert_eq!(items[0].bytes.as_slice(), read, "the item keeps its bytes");
    assert_eq!(items[2].bytes.as_slice(), broken, "all that is no answer");
}

#[test]
fn a_modbus_answer_is_found_behind_noise_and_a_request() {
    let with_sum = |body: &[u8]| [body, &crc16_modbus(body)].concat();
    let request = with_sum(&[1, 3, 0, 0, 0, 1]);
    let answers = [with_sum(&[1, 3, 2, 0x01, 0x2C]), with_sum(&[1, 0x11, 2, 7, 0xFF])];
    let items = of_uart("modbus", &[&[0x55], &request, &answers[0], &answers[1]]);
    let expected = [
        ("no answer", Verdict::Bad),
        ("function 3", Verdict::Ok),
        ("function 17", Verdict::Ok),
    ];
    assert_eq!(told(&items), expected, "both answers are whole");
    assert_eq!(items[0].bytes.as_slice(), [[0x55].as_slice(), &request].concat(), "the noise and the request");
}

#[test]
fn a_modbus_answer_begins_where_its_first_byte_came() {
    let with_sum = |body: &[u8]| [body, &crc16_modbus(body)].concat();
    let (request, answer) = (with_sum(&[1, 3, 0, 0, 0, 1]), with_sum(&[1, 3, 2, 0x01, 0x2C]));
    let spans = |chunks: &[&[u8]]| -> Vec<_> {
        let items = timed("modbus", "RxChunk", &rx_chunks(chunks));
        items.into_iter().map(|(span, item)| (item.title.to_string(), span.0)).collect()
    };
    let expected = [("no answer".to_owned(), 10), ("function 3".to_owned(), 20)];
    assert_eq!(spans(&[&request, &answer]), expected, "the answer is in the second chunk only");
    let both = [&request, &answer[..3]].concat();
    let expected = [("no answer".to_owned(), 10), ("function 3".to_owned(), 10)];
    assert_eq!(spans(&[&both, &answer[3..]]), expected, "its first bytes came with the request");
}

#[test]
fn the_time_of_a_clock_chip_is_read_from_its_registers() {
    let call = |addr: u8, register: u8, hour: u8| {
        let data = vec![0x09, 0x05, hour, 0x03, 0x23, 0x12, 0x26];
        let write = I2cPartOwned::Write { data: MaxLen::new(vec![register]).expect("short") };
        let read = I2cPartOwned::Read { len: Bytes::new(7), data: MaxLen::new(data).expect("short") };
        let call = I2cCallOwned {
            start: Nanos::new(0),
            end: Nanos::new(1),
            addr: I2cAddress::seven(addr).expect("7 bits"),
            parts: MaxLen::new(vec![write, read]).expect("two parts"),
            outcome: I2cOutcomeOwned::Done,
        };
        call.to_ww_bytes_owned().expect("it encodes")
    };
    let calls = [call(0x48, 0, 0x14), call(0x68, 0, 0x14), call(0x68, 0x0E, 0x14)];
    let items = decoded("clock_chip", I2C_CALL_PATH, &calls);
    assert_eq!(told(&items), [("2026-12-23 14:05:09", Verdict::Unchecked)], "one read of the time registers");

    // bit 6 selects 12 hours, bit 5 is the afternoon: 1 PM, 12 PM and 12 AM
    let calls = [call(0x68, 0, 0x61), call(0x68, 0, 0x72), call(0x68, 0, 0x52)];
    let items = decoded("clock_chip", I2C_CALL_PATH, &calls);
    let hours: Vec<_> = items.iter().map(|item| &item.title.as_str()[11..13]).collect();
    assert_eq!(hours, ["13", "12", "00"]);
}

#[test]
fn log_lines_have_their_level_and_the_last_one_counts() {
    let items = of_uart("log_lines", &[b"1 INFO up\r\n2 ERR", b"OR no link\r\n\r\nlast"]);
    let expected = [
        ("1 INFO up", Verdict::Unchecked),
        ("2 ERROR no link", Verdict::Bad),
        ("last", Verdict::Unchecked),
    ];
    assert_eq!(told(&items), expected, "an empty line is no item");
    let level = |item| match value(item, "level") {
        FieldValueOwned::Text(level) => level.to_string(),
        other => panic!("a text: {other:?}"),
    };
    assert_eq!(items.iter().map(level).collect::<Vec<_>>(), ["INFO", "ERROR", "none"]);
}

#[test]
fn frames_are_found_by_their_start_byte_and_length() {
    let frame = |body: &[u8]| {
        let length = u8::try_from(body.len()).expect("short");
        let head = [[0xA5, length].as_slice(), body].concat();
        [head.as_slice(), &[crc8(&head)]].concat()
    };
    let whole = frame(&[1, 0xA5, 3]);
    let mut broken = frame(&[4]);
    broken[3] ^= 1;
    let rest = [&whole[3..], broken.as_slice(), [0x00].as_slice(), frame(&[]).as_slice()].concat();
    let items = of_uart("length_frame", &[b"noise", &whole[..3], &rest]);
    let verdicts: Vec<_> = items.iter().map(|item| item.verdict).collect();
    assert_eq!(verdicts, [Verdict::Ok, Verdict::Bad, Verdict::Ok], "a start byte inside a frame starts none");
    let lengths: Vec<_> = items.iter().map(|item| integer(item, "length")).collect();
    assert_eq!(lengths, [3, 1, 0]);
    assert_eq!(items[0].bytes.as_slice(), [1, 0xA5, 3], "the bytes between the length and the checksum");

    // a stray start byte, whose length reaches into the frame behind it
    let items = of_uart("length_frame", &[&[0xA5, 2], &frame(&[0x42])]);
    let last = items.last().map(|item| (item.verdict, item.bytes.to_vec()));
    assert_eq!(last, Some((Verdict::Ok, vec![0x42])), "the frame behind it is whole");
}
