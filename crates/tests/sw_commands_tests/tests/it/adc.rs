//! A dongle with a converter and pins: its channels record when named, and the edges of a pin only then (ADC-1).

use crate::Bench;
use crate::asked::answer;
use crate::record::{record, sources};
use crate::sources::sources as listed;
use eventfull_view::Texts;
use eventfull_view::decode::DecoderKind;
use serde_json::json;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::TapeRun;
use sw_capture::eventfull_store::Catalogue;
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_mock_portwright::{MockPortwright, Scene};
use sw_session_api::{SourceInfoOwned, SourceKind};
use sw_settings::SessionSettings;
use wire_weaver::by_path::decode;
use ww_gpio::IoPinEvent;
use ww_si::prefix::Micro;
use ww_si::units::Volt;
use ww_si::{Fixed, Millis};

/// The edges of the first pin.
const EDGES: &str = "gpio[0].pin[0].event";
/// A channel of the converter.
const VDDA: &str = "adc.vdda";
/// Another one, in kelvins.
const TEMPERATURE: &str = "adc.temperature";

/// How long a test waits for the dongle, which runs on a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);

/// How long the dongle is away, longer than its clock ran before: the new one's readings lie after the old one's.
const AWAY: Duration = Duration::from_millis(500);

/// A bench whose `m0` is a dongle that sends the edges of its first pin.
fn dongled() -> (Bench, MockPortwright) {
    let (bench, mock) = (Bench::new(), MockPortwright::start());
    mock.feed(EDGES, None, &IoPinEvent::RisingEdge);
    bench.commands.mount("m0", mock.api()).expect("m0 is a role");
    (bench, mock)
}

/// The source of `m0` at `path`.
async fn source(bench: &Bench, path: &str) -> SourceInfoOwned {
    let all = listed(bench).await;
    let is_it = |source: &SourceInfoOwned| source.source.role.0.as_str() == "m0" && source.source.path.as_str() == path;
    all.into_iter().find(is_it).expect("the dongle has the source")
}

/// The paths of `m0` that record now.
async fn recording_now(bench: &Bench) -> Vec<String> {
    let recorded = bench.served.capture().recorded(&Bench::person()).await.expect("readable");
    let of_m0 = recorded.iter().filter(|source| source.role.0.as_str() == "m0");
    of_m0.map(|source| source.path.as_str().to_owned()).collect()
}

/// A recording of `m0` at `paths`.
fn of_m0(paths: &[&str]) -> RecordSpecOwned {
    RecordSpecOwned {
        sources: Some(sources("m0", paths)),
        onto: RecordOntoOwned::Gathering,
    }
}

/// The items of the only track of the run `at`, once it holds `count`.
async fn items(bench: &Bench, at: TapeRun, count: usize) -> Vec<Vec<u8>> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let filled = async {
        loop {
            let snapshot = store.snapshot().expect("the store is readable");
            let run = snapshot.runs.get(&at.run).expect("the run is written");
            let track = run.tracks.values().next().expect("one source, one track");
            let read = track.items(None, store.cache()).expect("the track reads");
            if read.items.len() >= count {
                return read.items.into_iter().map(|item| item.payload).collect();
            }
            tokio::task::yield_now().await;
        }
    };
    let filled = tokio::time::timeout(WAIT_MAX, filled).await;
    filled.unwrap_or_else(|_| panic!("the dongle sends {count} items in time"))
}

#[tokio::test]
async fn recording_everything_opens_no_pin_and_no_channel() {
    let (bench, _mock) = dongled();
    let everything = RecordSpecOwned { sources: None, onto: RecordOntoOwned::Gathering };
    record(&bench, everything).await.expect("the devices have streams");
    let recorded = recording_now(&bench).await;
    let named_alone = |path: &String| path.starts_with("gpio[") || path.starts_with("adc.");
    assert_eq!(recorded.iter().find(|path| named_alone(path)), None, "of {recorded:?}");
}

#[tokio::test]
async fn the_edges_of_a_pin_are_listed_and_record_when_named() {
    let (bench, _mock) = dongled();
    let edges = source(&bench, EDGES).await;
    assert_eq!((edges.kind, edges.live, edges.blocked), (SourceKind::Port, true, None), "a recording can open them");
    let tape = record(&bench, of_m0(&[EDGES])).await.expect("the pin sends its edges");
    assert_eq!(recording_now(&bench).await, [EDGES]);
    let seen = items(&bench, tape, 1).await;
    assert_eq!(decode::<IoPinEvent>(&seen[0]).expect("an edge"), IoPinEvent::RisingEdge);
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

#[tokio::test]
async fn a_channel_of_the_converter_is_recorded_in_volts() {
    let (bench, mock) = dongled();
    let vdda = source(&bench, VDDA).await;
    assert_eq!((vdda.kind, vdda.live, vdda.blocked), (SourceKind::Meter, true, None));
    let tape = record(&bench, of_m0(&[VDDA])).await.expect("the channel records");
    mock.advance(Millis::new(100));
    let seen = items(&bench, tape, 1).await;
    let microvolts = decode::<Fixed<Volt, Micro, i64>>(&seen[0]).expect("a voltage").get();
    assert!((3_000_000..3_600_000).contains(&microvolts), "the supply of the dongle's chip: {microvolts} uV");
    assert!(carries_channels(&bench, tape), "a reader of the tape knows the unit");
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

/// The lane, its card and `capture.ask` read a recorded channel in volts, by its path in the API the run carries:
/// the track of a property of a generic type names none.
#[tokio::test]
async fn a_recorded_channel_is_shown_in_volts() {
    // a scene moves the converter's clock; without one the mock takes every reading at zero, before the recording
    let (bench, mock) = (Bench::new(), MockPortwright::start_scene(Scene::Phone));
    bench.commands.mount("m0", mock.api()).expect("m0 is a role");
    let tape = record(&bench, of_m0(&[VDDA])).await.expect("the channel records");
    mock.advance(Millis::new(100));
    let seen = items(&bench, tape, 1).await;
    let volts = decode::<Fixed<Volt, Micro, i64>>(&seen[0]).expect("a voltage").get() as f64 / 1e6;

    let captures = bench.commands.captures();
    let snapshot = captures.store().snapshot().expect("the store is readable");
    let track = *snapshot.runs[&tape.run].tracks.keys().next().expect("one source, one track");
    let described = captures.store().described(tape.run).expect("the run is described");
    let def = described.track_by_id(track).expect("its track");
    let lane = bench.commands.item_decoders().for_described_track(&def.items, &described);
    assert_eq!(lane.kind(), DecoderKind::Fields, "not bytes");
    let number = lane.number(&seen[0], 0, "").expect("its number");
    assert!((number - volts).abs() < 1e-9, "{number} V on the lane, {volts} V recorded");
    let mut texts = Texts::default();
    lane.labels(&seen[0], 0, &mut texts);
    let label = texts.list(texts.list_since(0)).next().expect("a label").to_owned();
    assert!(label.ends_with(" V"), "{label}");

    let asked = json!({ "question": "stats", "track": VDDA });
    let shown = async {
        loop {
            mock.advance(Millis::new(100));
            let stats = answer(&bench, &asked).await;
            if stats["count"].as_u64().is_some_and(|count| count > 0) {
                break stats;
            }
            tokio::task::yield_now().await;
        }
    };
    let stats = tokio::time::timeout(WAIT_MAX, shown).await.expect("a reading taken while it records");
    let fields = stats["fields"].as_array().expect("fields");
    let volt = fields
        .iter()
        .find(|field| field["unit"] == "V")
        .unwrap_or_else(|| panic!("a field in volts: {stats}"));
    let most = volt["most"].as_f64().expect("a number");
    assert!((3.0..3.6).contains(&most), "the supply of the dongle's chip: {stats}");
}

/// The timeline groups lanes by the first name of their path (TL-378): the converter's.
#[tokio::test]
async fn the_channels_of_a_converter_share_the_group_of_its_name() {
    let (bench, _mock) = dongled();
    record(&bench, of_m0(&[VDDA, TEMPERATURE])).await.expect("the channels record");
    let captures = bench.commands.captures();
    let mut catalogue = Catalogue::new();
    catalogue.refresh(captures.store(), &[]).expect("the store is readable");
    let mut paths: Vec<_> = catalogue.tracks().facts().map(|track| track.path.join(".")).collect();
    paths.retain(|path| path.starts_with("adc."));
    paths.sort_unstable();
    assert_eq!(paths, [TEMPERATURE, VDDA], "one group, a lane each");
}

#[tokio::test]
async fn a_channel_is_read_as_often_as_the_settings_say() {
    let (bench, mock) = dongled();
    let every = Millis::new(3_600_000);
    bench
        .commands
        .use_session_settings(SessionSettings { adc_read_every: every, ..SessionSettings::default() });
    let begun = tokio::time::Instant::now();
    let tape = record(&bench, of_m0(&[VDDA])).await.expect("the channel records");
    mock.advance(Millis::new(100));
    let first = items(&bench, tape, 1).await.len();
    // From here the session's time goes on by these steps alone.
    tokio::time::pause();
    let step = Millis::new(60_000);
    while items(&bench, tape, first).await.len() == first {
        mock.advance(step);
        tokio::time::advance(Duration::from_millis(u64::from(step.get()))).await;
    }
    assert!(
        begun.elapsed() >= Duration::from_millis(u64::from(every.get())),
        "read again after {:?}",
        begun.elapsed()
    );
}

#[tokio::test]
async fn a_channel_goes_on_once_its_device_is_back() {
    let (bench, mock) = dongled();
    let tape = record(&bench, of_m0(&[VDDA])).await.expect("the channel records");
    mock.advance(Millis::new(100));
    items(&bench, tape, 1).await;
    bench.commands.unmount("m0");
    let before = items(&bench, tape, 1).await.len();
    tokio::time::sleep(AWAY).await;
    let back = MockPortwright::start();
    bench.commands.mount("m0", back.api()).expect("m0 is a role");
    back.advance(Millis::new(100));
    // One reading can have been on its way when the device left.
    items(&bench, tape, before + 2).await;
}

/// Whether the run `at` holds the API the channels are recorded with.
fn carries_channels(bench: &Bench, at: TapeRun) -> bool {
    let described = bench.commands.captures().store().described(at.run).expect("the run tells its APIs");
    described.bundles.contains_key(&sw_adc::tracks::hash())
}
