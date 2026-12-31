//! A project that keeps the signals of its CAN bus shows them by themselves as the bus is recorded (CAN-6): after a new
//! start and on another PC, but not once the person took them away. Nothing is sent on the way.

use crate::data::path;
use crate::data_files::{part, put};
use crate::project::at;
use crate::reads::{everything, listed, page, query, unfiltered};
use crate::record::{TURNS_MAX, record, recorded, sources};
use crate::{Bench, WALL_ZERO};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, NewPartOwned};
use sw_api_types::{SessionTime, TapeRun, TimeRange};
use sw_can_items::CanMessageOwned;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{RunId, Tick};
use sw_capture_api::{Capture as _, ItemFilterOwned, RecordOntoOwned, RecordSpecOwned};
use sw_commands::Limits;
use sw_decode::OUTPUT_DIMENSION;
use sw_decode_api::{
    About, BadFile, BadParams, DecodeFile, Decoder, DecoderKind, FileDecoder, Input, ItemType, MakeDecoder, NotAnItem, Output, Params,
    Port, no_params,
};
use sw_fake_can_bus::FakeCanBus;
use sw_session_api::{AttachmentId, Can as _, JobStateOwned, Jobs as _, Project as _, Session as _, SourceKind, Sources as _, Tapes as _};
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen};
use ww_can_bus::{CanId, FrameKind, FrameOwned};
use ww_si::units::Item;
use ww_si::{Count, Nanos, Second};

pub(crate) const ENGINE: &str = "files/can/engine.dbc";
pub(crate) const DBC: &str = r#"VERSION ""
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
pub(crate) const FRAMES: &str = "can[0].rx";
const ERRORS: &str = "can[0].bus_errors";
/// The outputs of the decoder that the file of the bus asks for.
const SIGNALS: [&str; 2] = ["messages", "Engine.Speed"];

/// A file whose decoder gives each frame back, and crashes after it where the file says "broken".
const BRITTLE: &str = "files/can/engine.brittle";

static BRITTLE_FILES: FileDecoder = FileDecoder { extension: "brittle", make: brittle };

inventory::submit!(sw_decode::LinkedFile(&BRITTLE_FILES));

fn brittle(file: &DecodeFile<'_>) -> Result<DecoderKind, BadFile> {
    let about = About {
        id: Cow::Owned(format!("brittle:{}", file.name)),
        name: Cow::Owned(file.name.to_owned()),
        description: Cow::Borrowed("Gives each frame back."),
        inputs: Cow::Owned(vec![Port::linked("frames", ItemType::linked("ww_can_bus", "RxFrame"))]),
        outputs: Cow::Owned(vec![Port::linked(SIGNALS[0], ItemType::of(&sw_items::ITEMS, "Text"))]),
        lines: &[],
    };
    Ok(DecoderKind::made(about, Arc::new(Brittle { is_broken: file.bytes == b"broken" })))
}

#[derive(Clone, Copy)]
struct Brittle {
    is_broken: bool,
}

impl MakeDecoder for Brittle {
    fn params(&self) -> Params {
        no_params()
    }

    fn make(&self, _params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        Ok(Box::new(*self))
    }
}

impl Decoder for Brittle {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        out.put(SIGNALS[0], input.span, input.item);
        assert!(!self.is_broken, "the test's crash");
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

/// The file [BRITTLE] decodes the first bus.
async fn attach_brittle(bench: &Bench) {
    let frames = sources("nb0", &[FRAMES]).into_inner().remove(0);
    let lanes = MaxLen::new(Vec::new()).expect("none");
    bench
        .served
        .session()
        .can()
        .attach_dbc(&Bench::person(), frames, path(BRITTLE), lanes)
        .await
        .expect("it attaches");
}

/// A CAN adapter as `nb0` of `bench`.
pub(crate) fn adapter(bench: &Bench) -> Arc<FakeCanBus> {
    let device = Arc::new(FakeCanBus::new());
    bench.commands.mount("nb0", device.clone()).expect("nb0 is a role");
    device
}

/// A bench on files with the adapter, whose project keeps the file of the bus and, as `dbc`, the DBC file it names.
pub(crate) async fn with_bus_file(dbc: Option<&str>) -> (Bench, Arc<FakeCanBus>) {
    let bench = Bench::on_files();
    let device = adapter(&bench);
    put(&bench, &Bench::person(), BUS, BUS_TEXT).await;
    if let Some(dbc) = dbc {
        put(&bench, &Bench::person(), ENGINE, dbc).await;
    }
    (bench, device)
}

/// The person records the stream of the adapter at `path`.
pub(crate) async fn records(bench: &Bench, path: &str) -> TapeRun {
    let spec = RecordSpecOwned {
        sources: Some(sources("nb0", &[path])),
        onto: RecordOntoOwned::Gathering,
    };
    record(bench, spec).await.expect("it records")
}

/// The first bus receives the frame of the engine at 800 turns a minute.
pub(crate) fn receive(device: &FakeCanBus) {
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

/// The runs that ended and show messages on the timeline, those of an earlier start too, each with how many.
fn messages_shown(bench: &Bench) -> Vec<(RunId, u64)> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let state = store.project().state();
    let mut shown = Vec::new();
    for run in sw_capture::runs_on_timeline(store, &state) {
        let described = store.described(run).expect("the run reads");
        let mut outputs = described.tracks.values();
        let made = outputs.find(|def| def.dimensions.iter().any(|name| name.name == OUTPUT_DIMENSION && name.value == SIGNALS[0]));
        let Some(track) = made.map(track_def_id) else { continue };
        let held = store.read_run(run).expect("the run ended");
        shown.push((run, held.chain_of(track).event_reads(track).expect("the track reads").len()));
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
pub(crate) fn ended(bench: Bench) -> tempfile::TempDir {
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

/// The first bus is recorded with one frame, its decoding comes to its end and the project is saved as the file given back;
/// with the run of the messages.
async fn saved_with_signals(bench: &Bench, device: &FakeCanBus) -> (PathBuf, RunId) {
    records_a_frame(bench, device).await;
    decodings_end(bench, 1).await;
    let shown = messages_shown(bench);
    let [(run, 1)] = shown.as_slice() else {
        panic!("one message: {shown:?}")
    };
    let file = bench.root.path().join("engine.wwt");
    bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
    (file, *run)
}

/// The first bus is recorded, receives a frame and stops.
async fn records_a_frame(bench: &Bench, device: &FakeCanBus) {
    let tape = records(bench, FRAMES).await;
    receive(device);
    recorded(bench, tape, 1).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
}

/// The app started again an hour later on the project `file`, whose messages are the run `saved`; with the adapter there.
async fn started_again(bench: Bench, file: &Path, saved: RunId) -> (Bench, Arc<FakeCanBus>) {
    let later = Tick(WALL_ZERO.0 + 3_600_000_000_000);
    let again = Bench::on_files_again(ended(bench), [9; 16], later, Limits::default());
    again.served.session().open(&Bench::person(), at(file)).await.expect("it opens");
    assert_eq!(messages_shown(&again), [(saved, 1)], "saved with the project");
    let device = adapter(&again);
    (again, device)
}

/// The items of the track `name` whose line holds `text`, as an agent reads them.
async fn lines(bench: &Bench, name: &str, text: &str) -> Vec<String> {
    let tracks = listed(bench, everything()).await;
    let named = tracks.iter().find(|info| info.name.as_str().contains(name));
    let track = named.unwrap_or_else(|| panic!("no track {name}: {tracks:?}")).track;
    let all = TimeRange::new(SessionTime::new(Nanos::new(i64::MIN)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
    let text = MaxLen::new(text.to_owned()).expect("short");
    let filter = ItemFilterOwned { text: Some(text), ..unfiltered() };
    let mut query = query(track, all);
    query.filter = filter;
    page(bench, query).await.items.iter().map(|item| item.line.as_str().to_owned()).collect()
}

/// The items of both crates come back with their definitions, their text and their filters.
#[tokio::test(start_paused = true)]
async fn a_message_a_signal_and_a_packet_open_again_with_the_project() {
    let (bench, device) = with_bus_file(Some(DBC)).await;
    let capture = bench.root.path().join("dump.pcapng");
    crate::capture_texts::commented(&capture);
    crate::capture_texts::open_commented(&bench, &capture).await;
    let (file, saved) = saved_with_signals(&bench, &device).await;

    let (again, _device) = started_again(bench, &file, saved).await;
    let opened = again.served.session().current(&Bench::person()).await.expect("one is open");
    again.served.session().attach(&Bench::agent(), opened.id).await.expect("the agent may");
    crate::capture_texts::assert_commented(&again).await;
    for name in ["messages", "Engine.Speed"] {
        let shown = lines(&again, name, "800").await;
        assert!(matches!(shown.as_slice(), [line] if line.contains("800")), "{name}: {shown:?}");
        assert_eq!(lines(&again, name, "801").await, [""; 0], "{name}");
    }
    assert_eq!(crate::defined::undefined(&again), [""; 0], "every type is defined in its run");
}

#[tokio::test(start_paused = true)]
async fn signals_saved_with_the_project_are_not_there_twice_after_a_new_start() {
    let (bench, device) = with_bus_file(Some(DBC)).await;
    let (file, saved) = saved_with_signals(&bench, &device).await;
    let (again, device) = started_again(bench, &file, saved).await;
    records_a_frame(&again, &device).await;
    decodings_end(&again, 2).await;
    let shown = messages_shown(&again);
    assert_eq!(shown.iter().map(|(_, count)| *count).collect::<Vec<_>>(), [1, 1], "one of each recording");
    assert!(shown.iter().all(|(run, _)| *run != saved), "the new one took its place");
    assert_untouched(&device);
}

#[tokio::test(start_paused = true)]
async fn signals_whose_frames_were_removed_stay() {
    let (bench, device) = with_bus_file(Some(DBC)).await;
    let (file, saved) = saved_with_signals(&bench, &device).await;
    let (again, device) = started_again(bench, &file, saved).await;
    let person = Bench::person();
    let session = again.served.session();
    let tapes = session.tapes().list(&person).await.expect("listed").into_inner();
    for tape in tapes {
        session.tapes().remove(&person, tape.tape).await.expect("a tape of the project");
    }
    records_a_frame(&again, &device).await;
    decodings_end(&again, 1).await;
    let shown = messages_shown(&again);
    assert_eq!(shown.len(), 2, "the saved one and that of the new recording: {shown:?}");
    assert!(shown.contains(&(saved, 1)), "nothing decodes it again");
    assert_untouched(&device);
}

#[tokio::test(start_paused = true)]
async fn a_decoding_that_fails_keeps_the_signals_saved() {
    let bench = Bench::on_files();
    let device = adapter(&bench);
    put(&bench, &Bench::person(), BRITTLE, "whole").await;
    attach_brittle(&bench).await;
    let (file, saved) = saved_with_signals(&bench, &device).await;
    let (again, device) = started_again(bench, &file, saved).await;
    let broken = NewPartOwned { replace: true, ..part(BRITTLE, 0, "broken", true) };
    again
        .served
        .data()
        .put_file(&Bench::person(), broken)
        .await
        .expect("it takes the place of the other");
    attach_brittle(&again).await;
    decodings_end(&again, 1).await;
    let jobs = again.served.session().jobs().list(&Bench::person()).await.expect("listed").into_inner();
    assert!(jobs.iter().any(|job| matches!(job.state, JobStateOwned::Failed { .. })), "{jobs:?}");
    assert!(messages_shown(&again).contains(&(saved, 1)), "what was decoded before the start stays");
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
