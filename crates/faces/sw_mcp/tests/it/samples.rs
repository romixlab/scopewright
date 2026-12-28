//! `capture.samples` over MCP (SCR-1, AI-11): a range longer than a reply comes whole over repeated calls, evenly
//! sampled tracks by their exact rate, and an item no reply has room for is refused with the limit.

use crate::Bench;
use serde_json::{Value, json};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_capture_api::{Capture as _, MADE_NUMBERS_MAX, NewTrackOwned, NewTracksOwned, SampledOwned, TrackKind};
use sw_api_types::{SessionTime, TrackRef};
use sw_settings::{McpSettings, ReplySize};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::exact_units::Unit;
use ww_si::units::Hertz;
use ww_si::ww_numeric::NumericValue;
use ww_si::{AnyQuantityOwned, Fixed, Nanos, Prefix, SIExprOwned};

/// A second of sound at 48 kHz.
const SECOND: usize = 48_000;
/// Calls after which a range that never ends fails its test.
const CALLS_MAX: usize = 200;
/// How often the test looks whether the recording holds what the device sent.
const ARRIVE_TRIES_MAX: usize = 1_000;

fn when(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

/// `value` in `U`.
fn quantity<U: Unit>(value: f64) -> AnyQuantityOwned {
    let unit = SIExprOwned::from(U::EXPR);
    AnyQuantityOwned { prefix: Prefix::Unit, value: NumericValue::F64(value), unit }
}

/// Makes a track of `kind` as the person.
async fn made(bench: &Bench, kind: TrackKind, sampled: Option<SampledOwned>) -> TrackRef {
    let name = MaxLen::new("noise".to_owned()).expect("short");
    let unit = MaxLen::new("V".to_owned()).expect("short");
    let track = NewTrackOwned { name, kind, unit, sampled };
    let tracks = NewTracksOwned { tape: None, tracks: MaxLen::new(vec![track]).expect("one") };
    let reply = bench.served.capture().create_tracks(&CallContext::local(), tracks).await;
    reply.expect("the track is made")[0]
}

/// `count` numbers that take many digits, the same each time.
fn noise(count: usize) -> Vec<f64> {
    let mut state = 1_u32;
    let next = |_| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(state) / f64::from(u32::MAX) - 0.5
    };
    (0..count).map(next).collect()
}

/// A series of `values`, one every 48,000th of a second from 0 on.
async fn sound(bench: &Bench, values: &[f64]) -> TrackRef {
    let sampled = SampledOwned { start: when(0), period: quantity::<Hertz>(48_000.0), channels: 1 };
    let track = made(bench, TrackKind::Series, Some(sampled)).await;
    for part in values.chunks(MADE_NUMBERS_MAX) {
        let part = MaxLen::new(part.to_vec()).expect("a call's worth");
        let held = bench.served.capture().append_samples(&CallContext::local(), track, part, None).await;
        held.expect("they go on");
    }
    track
}

/// Records `count` currents of the device, each a milliampere more than the one before, and gives the track once it
/// holds them all. Each comes at a time of its own.
async fn currents(bench: &Bench, count: i32) -> Value {
    let spec = json!({ "sources": [{ "role": "pw0", "path": "plug.current" }], "onto": "Gathering" });
    bench.ok("execute", json!({ "path": "capture.record", "args": { "spec": spec } })).await;
    for current in 1..=count {
        bench.device.plug().measure(Fixed::new(current));
    }
    let every = json!({ "path": "capture.tracks", "args": { "filter": {}, "limit": 10 } });
    for _try in 0..ARRIVE_TRIES_MAX {
        let listed = bench.ok("query", every.clone()).await;
        let tracks = listed["Ok"]["tracks"].as_array().expect("the tracks");
        if let Some(track) = tracks.iter().find(|track| track["kind"] == "Series") {
            let held = whole(bench, &track["track"]).await;
            if i32::try_from(values(&held).len()) == Ok(count) {
                bench.ok("execute", json!({ "path": "capture.stop" })).await;
                return track["track"].clone();
            }
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the recording does not get what the device sends");
}

/// The reference to `track` as `capture.tracks` tells it.
fn whole_reference(track: TrackRef) -> Value {
    let record: String = track.run.record.iter().map(|byte| format!("{byte:02x}")).collect();
    let run = json!({ "record": record, "nonce": track.run.nonce.to_string() });
    json!({ "run": run, "track": track.track.0.to_string() })
}

/// The arguments that read `track`, from the sample after `after` on where one is named.
fn asked(track: &Value, after: &Value) -> Value {
    let range = json!({ "start": "0 s", "end": "1000 s" });
    let mut spec = json!({ "track": track, "channel": 0, "range": range });
    if !after.is_null() {
        spec["after"] = after.clone();
    }
    json!({ "path": "capture.samples", "args": { "spec": spec }, "wait_ms": 8_000 })
}

/// Every block of `track`, as an agent takes them: call after call, each from the last sample it has.
async fn whole(bench: &Bench, track: &Value) -> Vec<Value> {
    let mut blocks: Vec<Value> = Vec::new();
    for _call in 0..CALLS_MAX {
        let after = blocks.last().map_or(Value::Null, |block| block["last"].clone());
        let reply = bench.ok("follow", asked(track, &after)).await;
        let items = reply["items"].as_array().expect("a list of blocks");
        assert!(reply["opened"]["Err"].is_null(), "the read is refused: {reply}");
        blocks.extend(items.iter().cloned());
        if reply["ended"] == true {
            return blocks;
        }
        assert!(!items.is_empty(), "nothing came, and no error: {reply}");
    }
    panic!("the range never ends")
}

/// The values of `blocks`, in order.
fn values(blocks: &[Value]) -> Vec<f64> {
    let of = |block: &Value| block["values"].as_array().expect("numbers").clone();
    blocks.iter().flat_map(of).map(|value| value.as_f64().expect("a number")).collect()
}

#[tokio::test]
async fn a_second_of_sound_comes_whole_by_its_exact_rate() {
    let bench = Bench::new().await;
    let written = noise(SECOND);
    let track = sound(&bench, &written).await;
    let blocks = whole(&bench, &whole_reference(track)).await;
    let read = values(&blocks);
    assert_eq!(read.len(), written.len(), "each sample once");
    for (nth, (read, written)) in read.iter().zip(&written).enumerate() {
        assert!(
            (read - written).abs() <= written.abs() * 5e-6,
            "sample {nth} in order, with six digits: {read}, not {written}"
        );
    }
    let mut nth = 0;
    for block in &blocks {
        let even = &block["times"]["Even"];
        assert_eq!(even["rate"], json!({ "num": 48_000, "den": 1 }), "{even}");
        assert_eq!(block["lost"], "0 item", "nothing is lost between two calls");
        let start = nanos(&even["start"]);
        assert_eq!(start, i64::try_from(nth * 1_000_000_000 / SECOND).expect("a second"), "sample {nth}");
        nth += block["values"].as_array().expect("numbers").len();
    }
}

/// The nanoseconds of a time as an answer writes it, such as `0.0213 s`.
fn nanos(time: &Value) -> i64 {
    let text = time.as_str().and_then(|text| text.strip_suffix(" s")).expect("a time in seconds");
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    format!("{whole}{part:0<9}").parse().expect("digits")
}

#[tokio::test]
async fn samples_at_times_of_their_own_come_whole_too() {
    let bench = Bench::new().await;
    let count = 4_000;
    let track = currents(&bench, count).await;
    let blocks = whole(&bench, &track).await;
    assert!(blocks.len() > 1, "more than one block: {count} samples");
    let milliamperes: Vec<_> = values(&blocks).into_iter().map(|value| (value * 1_000.0).round()).collect();
    assert_eq!(milliamperes, (1..=count).map(f64::from).collect::<Vec<_>>(), "each sample once, in order");
}

#[tokio::test]
async fn a_block_no_reply_has_room_for_is_refused_with_the_limit() {
    let reply_max = ReplySize::new(4_096);
    let bench = Bench::with(McpSettings { reply_max, ..McpSettings::default() }).await;
    let track = sound(&bench, &noise(SECOND)).await;
    let refused = bench.error("follow", asked(&whole_reference(track), &Value::Null)).await;
    assert!(refused.contains("4096"), "the limit is named: {refused}");
}

#[tokio::test]
async fn a_command_that_takes_a_bare_id_takes_the_whole_reference_too() {
    let bench = Bench::new().await;
    let track = sound(&bench, &noise(8)).await;
    let whole = whole_reference(track);
    for path in ["session.exports.offers", "session.analyses.offers"] {
        let ask = |given: &Value| json!({ "path": path, "args": { "track": given } });
        let by_id = bench.ok("query", ask(&whole["track"])).await;
        assert!(by_id["Ok"].is_array(), "{path}: {by_id}");
        assert_eq!(bench.ok("query", ask(&whole)).await, by_id, "{path}");
    }
    let other = json!({ "track": whole["track"], "lane": 1 });
    let refused = bench.error("query", json!({ "path": "session.exports.offers", "args": { "track": other } })).await;
    assert!(refused.contains("track"), "anything else is no reference: {refused}");
}

#[tokio::test]
async fn a_read_the_track_refuses_says_why() {
    let bench = Bench::new().await;
    let track = sound(&bench, &noise(8)).await;
    // a sample that is not there, as one of a track that changed
    let gone = json!({ "track": whole_reference(track), "at": "500 s", "nth": 0 });
    let reply = bench.ok("follow", asked(&whole_reference(track), &gone)).await;
    assert_eq!((&reply["items"], &reply["ended"]), (&json!([]), &json!(true)), "{reply}");
    assert!(reply["opened"]["Err"].to_string().contains("UnknownItem"), "{reply}");
    assert!(reply["opened"]["means"].is_string(), "in words too: {reply}");
}
