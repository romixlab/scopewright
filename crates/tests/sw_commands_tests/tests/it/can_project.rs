//! A project that keeps the signals of its CAN bus shows them by themselves as the bus is recorded (CAN-6): after a new
//! start and on another PC, but not once the person took them away. Nothing is sent on the way.

use crate::data_files::{part, put};
use crate::project::at;
use crate::record::{TURNS_MAX, record, recorded, sources};
use crate::{Bench, WALL_ZERO};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, NewPartOwned};
use sw_api_types::TapeRun;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_commands::Limits;
use sw_decode::OUTPUT_DIMENSION;
use sw_fake_can_bus::FakeCanBus;
use sw_items::can::CanMessageOwned;
use sw_session_api::{AttachmentId, JobStateOwned, Jobs as _, Project as _, Session as _, SourceKind, Sources as _};
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen};
use ww_can_bus::{CanId, FrameKind, FrameOwned};
use ww_si::Second;

const ENGINE: &str = "files/can/engine.dbc";
const DBC: &str = r#"VERSION ""
BU_: Ecu Dash
BO_ 256 Engine: 8 Ecu
 SG_ Speed : 0|16@1+ (0.25,0) [0|16000] "rpm" Dash
"#;
/// The file of the bus `can[0]` of `nb0`.
const BUS: &str = "files/can/nb0/can[0].toml";
const BUS_TEXT: &str = r#"format = "scopewright-can-bus"
version = 1
dbc = "files/can/engine.dbc"
lanes = ["Engine.Speed"]

[[frame]]
name = "wake up"
id = "0x123"
data = "01 A0"
every = "100 ms"
"#;
const FRAMES: &str = "can[0].rx";
const ERRORS: &str = "can[0].bus_errors";
/// The outputs of the decoder that the file of the bus asks for.
const SIGNALS: [&str; 2] = ["messages", "Engine.Speed"];

/// A CAN adapter as `nb0` of `bench`.
fn adapter(bench: &Bench) -> Arc<FakeCanBus> {
    let device = Arc::new(FakeCanBus::new());
    bench.commands.mount("nb0", device.clone()).expect("nb0 is a role");
    device
}

/// A bench on files with the adapter, whose project keeps the file of the bus and, as `dbc`, the DBC file it names.
async fn with_bus_file(dbc: Option<&str>) -> (Bench, Arc<FakeCanBus>) {
    let bench = Bench::on_files();
    let device = adapter(&bench);
    put(&bench, &Bench::person(), BUS, BUS_TEXT).await;
    if let Some(dbc) = dbc {
        put(&bench, &Bench::person(), ENGINE, dbc).await;
    }
    (bench, device)
}

/// The person records the stream of the adapter at `path`.
async fn records(bench: &Bench, path: &str) -> TapeRun {
    let spec = RecordSpecOwned {
        sources: Some(sources("nb0", &[path])),
        onto: RecordOntoOwned::Gathering,
    };
    record(bench, spec).await.expect("it records")
}

/// The first bus receives the frame of the engine at 800 turns a minute.
fn receive(device: &FakeCanBus) {
    let [low, high] = 3_200_u16.to_le_bytes();
    let frame = FrameOwned {
        id: CanId::standard(256).expect("11 bits"),
        kind: FrameKind::Data,
        data: MaxLen::new(vec![low, high, 0, 0, 0, 0, 0, 0]).expect("short"),
    };
    device.buses()[0].receive(Second::milli(1_u16), frame);
}

/// The outputs of the decoders attached, each with the role of its attachment.
async fn attached(bench: &Bench) -> Vec<(String, String)> {
    let listed = bench.served.session().sources().list(&Bench::person()).await.expect("listed").into_inner();
    let decoded = listed.into_iter().filter(|info| info.kind == SourceKind::Decoded);
    decoded
        .map(|info| (info.source.role.0.as_str().to_owned(), info.source.path.as_str().to_owned()))
        .collect()
}

/// The names of [attached].
async fn outputs(bench: &Bench) -> Vec<String> {
    attached(bench).await.into_iter().map(|(_, output)| output).collect()
}

/// The messages decoded so far, as text.
fn messages(bench: &Bench) -> Vec<String> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let mut all = Vec::new();
    for (run, of) in &snapshot.runs {
        let described = store.described(*run).expect("the run reads");
        let is_messages = |name: &str, value: &str| name == OUTPUT_DIMENSION && value == SIGNALS[0];
        let made = described
            .tracks
            .values()
            .filter(|def| def.dimensions.iter().any(|dimension| is_messages(&dimension.name, &dimension.value)));
        for track in made.filter_map(|def| of.tracks.get(&track_def_id(def))) {
            for item in track.items(None, store.cache()).expect("the track reads").items {
                let message = CanMessageOwned::from_ww_bytes_owned(&item.payload).expect("a message");
                let values: Vec<_> = message.signals.iter().map(|signal| signal.value.to_string()).collect();
                all.push(format!("{} {}", message.name.as_str(), values.join(" ")));
            }
        }
    }
    all
}

/// The messages once there are any, with the paused clock let on, as a decoder looks for more every quarter second.
async fn decoded(bench: &Bench) -> Vec<String> {
    for _ in 0..TURNS_MAX {
        let seen = messages(bench);
        if !seen.is_empty() {
            return seen;
        }
        tokio::time::advance(Duration::from_millis(50)).await;
        tokio::task::yield_now().await;
    }
    panic!("no message was decoded");
}

/// How many messages the timeline shows of the runs that ended, those of an earlier start too.
fn messages_shown(bench: &Bench) -> u64 {
    let captures = bench.commands.captures();
    let store = captures.store();
    let state = store.project().state();
    let mut shown = 0;
    for run in sw_capture::runs_on_timeline(store, &state) {
        let described = store.described(run).expect("the run reads");
        let mut outputs = described.tracks.values();
        let made = outputs.find(|def| def.dimensions.iter().any(|name| name.name == OUTPUT_DIMENSION && name.value == SIGNALS[0]));
        let Some(track) = made.map(track_def_id) else { continue };
        let held = store.read_run(run).expect("the run ended");
        shown += held.chain_of(track).event_reads(track).expect("the track reads").len();
    }
    shown
}

/// Lets the paused clock on until `count` decodings or more were listed and all ended.
async fn decodings_end(bench: &Bench, count: usize) {
    let session = bench.served.session();
    for _ in 0..TURNS_MAX {
        let mut jobs = session.jobs().list(&Bench::person()).await.expect("listed").into_inner();
        jobs.retain(|job| job.phase.as_str().starts_with("decoder-"));
        if jobs.len() >= count && jobs.iter().all(|job| job.state != JobStateOwned::Running) {
            return;
        }
        tokio::time::advance(Duration::from_millis(50)).await;
        tokio::task::yield_now().await;
    }
    panic!("the decodings go on");
}

/// Nothing was sent on a bus of `device`, and none was changed.
fn assert_untouched(device: &FakeCanBus) {
    for bus in device.buses() {
        assert_eq!((bus.sent().len(), bus.changes_asked()), (0, 0));
    }
}

/// Opens the project `file` in `bench`, with the adapter there, and records its bus.
async fn opened_and_recorded(bench: &Bench, file: &Path) {
    bench.served.session().open(&Bench::person(), at(file)).await.expect("it opens");
    let device = adapter(bench);
    assert!(outputs(bench).await.is_empty(), "opening alone attaches nothing");
    let tape = records(bench, FRAMES).await;
    assert_eq!(outputs(bench).await, SIGNALS);
    receive(&device);
    recorded(bench, tape, 1).await;
    assert_eq!(decoded(bench).await, ["Engine 800"]);
    assert_untouched(&device);
}

/// Ends the app of `bench`; its folder stays.
fn ended(bench: Bench) -> tempfile::TempDir {
    let Bench { commands, served, device, hub, root, .. } = bench;
    // the project file is free once the app is gone
    drop((commands, served, device, hub));
    root
}

#[tokio::test(start_paused = true)]
async fn a_bus_shows_the_signals_its_project_keeps_and_leaves_the_undo() {
    let (bench, device) = with_bus_file(Some(DBC)).await;
    let front = bench.commands.focused();
    let before = bench.commands.next_steps(front);
    let tape = records(&bench, FRAMES).await;
    receive(&device);
    recorded(&bench, tape, 1).await;
    assert_eq!(decoded(&bench).await, ["Engine 800"]);
    assert_eq!(outputs(&bench).await, SIGNALS);
    assert_eq!(bench.commands.next_steps(front), before, "the person's next undo is what it was");

    let capture = bench.served.capture();
    capture.stop(&Bench::person(), None).await.expect("it records");
    records(&bench, FRAMES).await;
    assert_eq!(outputs(&bench).await, SIGNALS, "the decoder still attached follows the next recording too");
    assert!(bench.commands.take_notices().is_empty());
    assert_untouched(&device);
}

#[tokio::test(start_paused = true)]
async fn the_signals_come_back_after_a_new_start_and_on_another_pc() {
    let (bench, _) = with_bus_file(Some(DBC)).await;
    let file = bench.root.path().join("engine.wwt");
    bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
    let root = ended(bench);

    let other = Bench::on_files_at([2; 16], WALL_ZERO);
    let taken = other.root.path().join("taken.wwt");
    std::fs::copy(&file, &taken).expect("copied");

    let again = Bench::on_files_again(root, [7; 16], WALL_ZERO, Limits::default());
    opened_and_recorded(&again, &file).await;
    drop(again);
    opened_and_recorded(&other, &taken).await;
}

#[tokio::test(start_paused = true)]
async fn signals_saved_with_the_project_are_not_there_twice_after_a_new_start() {
    let (bench, device) = with_bus_file(Some(DBC)).await;
    let tape = records(&bench, FRAMES).await;
    receive(&device);
    recorded(&bench, tape, 1).await;
    assert_eq!(decoded(&bench).await, ["Engine 800"]);
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    decodings_end(&bench, 1).await;
    let file = bench.root.path().join("engine.wwt");
    bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
    let root = ended(bench);

    let again = Bench::on_files_again(root, [7; 16], WALL_ZERO, Limits::default());
    again.served.session().open(&Bench::person(), at(&file)).await.expect("it opens");
    assert_eq!(messages_shown(&again), 1, "saved with the project");
    let device = adapter(&again);
    let tape = records(&again, FRAMES).await;
    receive(&device);
    recorded(&again, tape, 1).await;
    again.served.capture().stop(&Bench::person(), None).await.expect("it records");
    decodings_end(&again, 2).await;
    assert_eq!(messages_shown(&again), 2, "one of each recording");
    assert_untouched(&device);
}

#[tokio::test(start_paused = true)]
async fn the_next_recording_shows_the_lanes_the_bus_file_names_then() {
    let (bench, device) = with_bus_file(Some(DBC)).await;
    records(&bench, FRAMES).await;
    let before = attached(&bench).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    let text = BUS_TEXT.replace(r#"["Engine.Speed"]"#, "[]");
    let changed = NewPartOwned { replace: true, ..part(BUS, 0, &text, true) };
    bench
        .served
        .data()
        .put_file(&Bench::person(), changed)
        .await
        .expect("it takes the place of the other");
    records(&bench, FRAMES).await;
    assert_eq!(attached(&bench).await, before[..1], "the same decoder without the lane");
    assert_untouched(&device);
}

#[tokio::test(start_paused = true)]
async fn signals_taken_away_stay_away_while_the_recording_goes_on() {
    let (bench, device) = with_bus_file(Some(DBC)).await;
    let person = Bench::person();
    records(&bench, FRAMES).await;
    let (role, _) = attached(&bench).await.remove(0);
    let id = role.strip_prefix("decoder-").and_then(|id| id.parse().ok()).expect("the number of the attachment");
    bench
        .served
        .session()
        .sources()
        .detach_decoder(&person, AttachmentId(id))
        .await
        .expect("it detaches");

    records(&bench, ERRORS).await;
    assert!(outputs(&bench).await.is_empty(), "another source joins");
    let capture = bench.served.capture();
    capture.stop(&person, Some(sources("nb0", &[FRAMES]))).await.expect("the errors go on");
    records(&bench, FRAMES).await;
    assert!(outputs(&bench).await.is_empty(), "the bus joins the same run again");

    capture.stop(&person, None).await.expect("it records");
    records(&bench, FRAMES).await;
    assert_eq!(outputs(&bench).await, SIGNALS, "a new recording begins with what the project keeps");
    assert_untouched(&device);
}

#[tokio::test(start_paused = true)]
async fn a_missing_or_broken_dbc_file_is_told_once_and_the_frames_record() {
    for (dbc, wanted) in [(None, "no such file"), (Some("not a DBC file"), ENGINE)] {
        let (bench, device) = with_bus_file(dbc).await;
        let tape = records(&bench, FRAMES).await;
        let said: Vec<_> = bench.commands.take_notices().into_iter().map(|notice| notice.text).collect();
        let [said] = said.as_slice() else { panic!("one notice: {said:?}") };
        assert!(said.contains("nb0 can[0]") && said.contains(ENGINE) && said.contains(wanted), "{said}");
        assert!(outputs(&bench).await.is_empty());

        receive(&device);
        recorded(&bench, tape, 1).await;
        // past the second in which a caller's next notice would be refused
        tokio::time::advance(Duration::from_secs(2)).await;
        records(&bench, ERRORS).await;
        assert!(bench.commands.take_notices().is_empty(), "told once");
        assert_untouched(&device);
    }
}
