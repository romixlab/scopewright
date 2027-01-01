//! CAN over the command API, against the fake adapter: frames on the timeline become the signals of a DBC file of the
//! project (CAN-6), and a frame is sent (CAN-7).

use crate::Bench;
use crate::data::path;
use crate::data_files::put;
use crate::record::{TURNS_MAX, record, recorded, sources};
use std::sync::Arc;
use std::time::Duration;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{AnswerOwned, LookupError, OutcomeOwned, SourceRefOwned};
use sw_can_items::{CanMessageOwned, SignalQuantityOwned, SignalStateOwned};
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture_api::{RecordOntoOwned, RecordSpecOwned};
use sw_decode::OUTPUT_DIMENSION;
use sw_fake_can_bus::FakeCanBus;
use sw_session_api::{Attached, Can as _, JobId, Jobs as _, Session as _, SessionError, SourceKind, Sources as _};
use wire_weaver::call::CallError;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen};
use ww_can_bus::{BusError, CanId, Direction, FrameKind, FrameOwned, Phase, ProtocolError};
use ww_si::{Count, Second};

inventory::submit!(sw_decode::LinkedFile(&sw_decode_dbc::DBC));

/// Where the project of the tests keeps its signals.
pub(crate) const ENGINE: &str = "files/can/engine.dbc";
/// A file with two messages and a mistake in its line 5.
pub(crate) const DBC: &str = r#"VERSION ""
BU_: Ecu Dash
BO_ 256 Engine: 8 Ecu
 SG_ Speed : 0|16@1+ (0.25,0) [0|16000] "rpm" Dash
 SG_ Broken : 0|x@1+ (1,0) [0|0] "" Dash
 SG_ Coolant : 16|8@1+ (1,-40) [-40|215] "degC" Dash
 SG_ State : 48|2@1+ (1,0) [0|0] "" Dash
VAL_ 256 State 0 "Off" 1 "Cranking" 2 "Running" ;
"#;

/// A bench with a CAN adapter as `nb0`.
pub(crate) fn on_bus() -> (Bench, Arc<FakeCanBus>) {
    let (bench, device) = (Bench::new(), Arc::new(FakeCanBus::new()));
    bench.commands.mount("nb0", device.clone()).expect("nb0 is a role");
    (bench, device)
}

/// `path` of the adapter.
fn of_nb0(path: &str) -> SourceRefOwned {
    sources("nb0", &[path]).into_inner().remove(0)
}

/// The frame of the engine: its speed in quarters of a turn a minute, its coolant above -40 °C, its state.
fn engine(speed: u16, coolant: u8, state: u8) -> FrameOwned {
    let [low, high] = speed.to_le_bytes();
    frame(256, &[low, high, coolant, 0, 0, 0, state, 0])
}

fn frame(id: u16, data: &[u8]) -> FrameOwned {
    FrameOwned {
        id: CanId::standard(id).expect("11 bits"),
        kind: FrameKind::Data,
        data: MaxLen::new(data.to_vec()).expect("short"),
    }
}

/// An item of a decoder as text.
fn told(track: &str, item: &[u8]) -> String {
    if item.is_empty() {
        return "unknown".to_owned();
    }
    if let Some(label) = track.strip_prefix("Engine.") {
        return match label {
            "State" => {
                let state = SignalStateOwned::from_ww_bytes_owned(item).expect("a state");
                state.label.map_or_else(|| "unnamed".to_owned(), MaxLen::into_inner)
            }
            _ => SignalQuantityOwned::from_ww_bytes_owned(item).expect("a quantity").value.to_string(),
        };
    }
    let message = CanMessageOwned::from_ww_bytes_owned(item).expect("a message");
    let signals = message.signals.iter().map(|signal| match &signal.label {
        Some(label) => format!("{}={}", signal.name.as_str(), label.as_str()),
        None => format!("{}={} {}", signal.name.as_str(), signal.value, signal.unit.as_str()),
    });
    format!("{}: {}", message.name.as_str(), signals.collect::<Vec<_>>().join(", "))
}

/// The items of every track a DBC file made, with when it began, then where the track's
/// value is unknown.
fn signals(bench: &Bench) -> Vec<String> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let mut all = Vec::new();
    for (run, of) in &snapshot.runs {
        let described = store.described(*run).expect("the run reads");
        for (def, track) in described.tracks.values().filter_map(|def| Some((def, of.tracks.get(&track_def_id(def))?))) {
            let output = def.dimensions.iter().find(|dimension| dimension.name == OUTPUT_DIMENSION);
            let Some(output) = output.map(|output| output.value.clone()) else {
                continue;
            };
            let items = track.items(None, store.cache()).expect("the track reads").items;
            let ms = |nanos: i64| nanos / 1_000_000;
            all.extend(
                items
                    .iter()
                    .map(|item| format!("{output} at {} ms: {}", ms(item.start), told(&output, &item.payload))),
            );
            let gaps = store.gaps(*run, track_def_id(def));
            all.extend(
                gaps.iter()
                    .map(|gap| format!("{output} unknown from {} to {} ms", ms(gap.start().0), ms(gap.end().0))),
            );
        }
    }
    all
}

/// The signals once the last one told is `last`, with the paused clock let on, as a decoder looks for more every quarter second.
async fn signalled(bench: &Bench, last: &str) -> Vec<String> {
    for _ in 0..TURNS_MAX {
        let seen = signals(bench);
        if seen.last().is_some_and(|told| told == last) {
            return seen;
        }
        tokio::time::advance(Duration::from_millis(50)).await;
        tokio::task::yield_now().await;
    }
    panic!("no {last:?} at the end: {:#?}", signals(bench));
}

#[tokio::test(start_paused = true)]
async fn the_frames_of_a_bus_become_the_signals_of_a_dbc_file() {
    let (bench, device) = on_bus();
    put(&bench, &Bench::person(), ENGINE, DBC).await;
    let spec = RecordSpecOwned {
        sources: Some(sources("nb0", &["can[0].rx"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("the bus records");
    let bus = &device.buses()[0];
    bus.receive(Second::milli(1_u16), engine(3_200, 60, 1));
    bus.receive(Second::milli(11_u16), engine(3_600, 60, 2));
    bus.receive(Second::milli(12_u16), frame(0x7FF, &[1]));
    bus.lose(Count::new(3));
    bus.receive(Second::milli(41_u16), engine(3_600, 61, 2));
    recorded(&bench, tape, 4).await;

    let lanes = ["Engine.Speed", "Engine.State"].map(|lane| MaxLen::new(lane.to_owned()).expect("short"));
    let lanes = MaxLen::new(lanes.to_vec()).expect("two");
    let can = bench.served.session();
    can.can()
        .attach_dbc(&Bench::person(), of_nb0("can[0].rx"), path(ENGINE), lanes)
        .await
        .expect("it attaches");
    let wanted = [
        "messages at 0 ms: Engine: Speed=800 rpm, Coolant=20 degC, State=Cranking",
        "messages at 10 ms: Engine: Speed=900 rpm, Coolant=20 degC, State=Running",
        "messages at 40 ms: Engine: Speed=900 rpm, Coolant=21 degC, State=Running",
        // a decoder that reads these messages hears of the lost frames too
        "messages unknown from 11 to 40 ms",
        "Engine.Speed at 0 ms: 800 rev/min",
        "Engine.Speed at 10 ms: 900 rev/min",
        "Engine.Speed unknown from 11 to 40 ms",
        "Engine.State at 0 ms: Cranking",
        "Engine.State at 10 ms: Running",
        "Engine.State unknown from 11 to 40 ms",
    ];
    // the same value ends the gap and is no new item
    let seen = signalled(&bench, wanted[wanted.len() - 1]).await;
    assert_eq!(seen, wanted, "the frame of no message is left out, and the lost ones leave the values unknown");
}

/// `file` attached to the first bus with `lanes`.
pub(crate) async fn attached(bench: &Bench, file: &str, lanes: &[&str]) -> Attached {
    let lanes: Vec<_> = lanes.iter().map(|lane| MaxLen::new((*lane).to_owned()).expect("short")).collect();
    let lanes = MaxLen::new(lanes).expect("a few");
    let session = bench.served.session();
    session
        .can()
        .attach_dbc(&Bench::person(), of_nb0("can[0].rx"), path(file), lanes)
        .await
        .expect("it attaches")
}

/// The outputs of the decoders attached, each with the role of its attachment.
pub(crate) async fn outputs(bench: &Bench) -> Vec<(String, String)> {
    let listed = bench.served.session().sources().list(&Bench::person()).await.expect("listed").into_inner();
    let decoded = listed.into_iter().filter(|info| info.kind == SourceKind::Decoded);
    decoded
        .map(|info| (info.source.role.0.as_str().to_owned(), info.source.path.as_str().to_owned()))
        .collect()
}

/// The ids of the jobs listed.
async fn jobs_listed(bench: &Bench) -> Vec<JobId> {
    let jobs = bench.served.session().jobs().list(&Bench::person()).await.expect("listed").into_inner();
    jobs.into_iter().map(|job| job.id).collect()
}

/// The signals once they are `wanted`, with the paused clock let on; those there are when they never are.
async fn settled(bench: &Bench, wanted: &[&str]) -> Vec<String> {
    for _ in 0..TURNS_MAX {
        if signals(bench) == wanted {
            break;
        }
        tokio::time::advance(Duration::from_millis(50)).await;
        tokio::task::yield_now().await;
    }
    signals(bench)
}

#[tokio::test(start_paused = true)]
async fn a_dbc_file_attached_again_changes_the_decoder_there() {
    let (bench, device) = on_bus();
    put(&bench, &Bench::person(), ENGINE, DBC).await;
    let spec = RecordSpecOwned {
        sources: Some(sources("nb0", &["can[0].rx"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("the bus records");
    device.buses()[0].receive(Second::milli(1_u16), engine(3_200, 60, 1));
    recorded(&bench, tape, 1).await;
    let message = "messages at 0 ms: Engine: Speed=800 rpm, Coolant=20 degC, State=Cranking";
    let speed = "Engine.Speed at 0 ms: 800 rev/min";
    let state = "Engine.State at 0 ms: Cranking";

    let first = attached(&bench, ENGINE, &["Engine.Speed"]).await.attachment;
    assert_eq!(settled(&bench, &[message, speed]).await, [message, speed]);
    let role = format!("decoder-{}", first.0);
    let named = |outputs: &[&str]| outputs.iter().map(|output| (role.clone(), (*output).to_owned())).collect::<Vec<_>>();

    let again = attached(&bench, ENGINE, &["Engine.State"]).await;
    assert_eq!((again.attachment, again.job), (first, None), "the decoder there takes the lanes");
    assert_eq!(
        settled(&bench, &[message, state]).await,
        [message, state],
        "each once, and the lane left out is gone"
    );
    assert_eq!(outputs(&bench).await, named(&["messages", "Engine.State"]));

    let jobs = jobs_listed(&bench).await;
    assert_eq!(attached(&bench, ENGINE, &["Engine.State"]).await.attachment, first);
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(settled(&bench, &[message, state]).await, [message, state]);
    assert_eq!(jobs_listed(&bench).await, jobs, "the same again decodes nothing anew");
    assert_eq!(device.buses()[0].changes_asked(), 0);
}

#[tokio::test(start_paused = true)]
async fn another_file_of_the_same_name_is_a_decoder_of_its_own() {
    let (bench, _) = on_bus();
    let other = "files/other/engine.dbc";
    for file in [ENGINE, other] {
        put(&bench, &Bench::person(), file, DBC).await;
    }
    let first = attached(&bench, ENGINE, &[]).await.attachment;
    let second = attached(&bench, other, &[]).await.attachment;
    assert_ne!(first, second);
    assert_eq!(attached(&bench, ENGINE, &["Engine.Speed"]).await.attachment, first);
    assert_eq!(outputs(&bench).await.len(), 3, "messages of both, a lane of the first");
}

#[tokio::test(start_paused = true)]
async fn a_dbc_file_tells_its_signals_and_the_line_of_a_mistake() {
    let (bench, _) = on_bus();
    put(&bench, &Bench::person(), ENGINE, DBC).await;
    let session = bench.served.session();
    let page = session.can().dbc(&Bench::agent(), path(ENGINE), None).await.expect("it opens as far as it can");
    let told: Vec<_> = page
        .signals
        .iter()
        .map(|signal| (signal.name.as_str(), signal.unit.as_str(), signal.has_names))
        .collect();
    assert_eq!(
        told,
        [
            ("Engine.Speed", "rpm", false),
            ("Engine.Coolant", "degC", false),
            ("Engine.State", "", true)
        ]
    );
    assert_eq!((page.messages, page.next, page.faulty), (Count::new(1), None, Count::new(1)));
    assert_eq!(page.faults.iter().map(|fault| fault.line.get()).collect::<Vec<_>>(), [5]);
}

#[tokio::test(start_paused = true)]
async fn a_frame_is_sent_once_and_the_bus_is_left_as_it_is() {
    let (bench, device) = on_bus();
    let session = bench.served.session();
    let sent = engine(3_200, 60, 1);
    session
        .can()
        .send(&Bench::person(), of_nb0("can[1]"), sent.clone())
        .await
        .expect("the bus takes it");
    let [first, second] = device.buses();
    assert_eq!((first.sent().len(), first.changes_asked(), second.changes_asked()), (0, 0, 0));
    assert_eq!(second.sent().into_iter().map(|sent| sent.frame).collect::<Vec<_>>(), [sent]);
}

#[tokio::test(start_paused = true)]
async fn a_frame_no_bus_carries_or_without_a_bus_is_refused() {
    let (bench, device) = on_bus();
    let session = bench.served.session();
    let person = Bench::person();
    let long = session.can().send(&person, of_nb0("can[0]"), frame(1, &[0; 9])).await;
    let long = long.expect_err("nine bytes are no classic frame").to_string();
    assert!(long.contains("at most 8 bytes"), "{long}");
    let nowhere = session.can().send(&person, of_nb0("can[7]"), frame(1, &[])).await;
    let nowhere = nowhere.expect_err("the adapter has two buses").to_string();
    assert!(nowhere.contains("no item at the path"), "{nowhere}");
    let away = sources("nb9", &["can[0]"]).into_inner().remove(0);
    let away = session.can().send(&person, away, frame(1, &[])).await;
    assert!(
        matches!(away, Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownRole }))),
        "{away:?}"
    );
    assert!(device.buses()[0].sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_before_it_sends() {
    let (bench, device) = on_bus();
    let served = bench.served.clone();
    let call = tokio::spawn(async move {
        let session = served.session();
        session.can().send(&Bench::agent(), of_nb0("can[0]"), frame(1, &[7])).await
    });
    assert_eq!(bench.pending().await[0].path.as_str(), "session.can.send");
    assert!(device.buses()[0].sent().is_empty(), "nothing goes out before the answer");
    bench.approve_next().await;
    call.await.expect("the task ends").expect("the person said yes");
    assert_eq!(device.buses()[0].sent().len(), 1);
    let acts = bench.acts().await;
    let [act] = acts.as_slice() else { panic!("one act: {acts:?}") };
    assert_eq!((act.path.as_str(), &act.outcome), ("session.can.send", &OutcomeOwned::Ok));
    assert_eq!((act.actor, act.approver), (Bench::agent_id(), Some(Bench::person_id())));
    assert_eq!(act.role.as_ref().map(|role| role.0.as_str()), Some("nb0"));
    assert!(act.args.contains("can[0]"), "the act names the bus: {:?}", act.args);
}

#[tokio::test(start_paused = true)]
async fn a_send_the_person_refuses_leaves_its_act() {
    let (bench, device) = on_bus();
    let served = bench.served.clone();
    let call = tokio::spawn(async move {
        let session = served.session();
        session.can().send(&Bench::agent(), of_nb0("can[0]"), frame(1, &[7])).await
    });
    let approval = bench.pending().await.remove(0);
    let no = AnswerOwned::Refuse { why: MaxLen::default() };
    bench.served.actors().answer(&Bench::person(), approval.id, no).await.expect("the person answers");
    call.await.expect("the task ends").expect_err("the person said no");
    assert!(device.buses()[0].sent().is_empty());
    let acts = bench.acts().await;
    let [act] = acts.as_slice() else { panic!("one act: {acts:?}") };
    assert_eq!((act.path.as_str(), &act.outcome), ("session.can.send", &OutcomeOwned::Denied));
    assert_eq!(act.role.as_ref().map(|role| role.0.as_str()), Some("nb0"));
}

#[tokio::test(start_paused = true)]
async fn each_send_leaves_an_act_with_its_outcome() {
    let (bench, _device) = on_bus();
    let (session, person) = (bench.served.session(), Bench::person());
    session.can().send(&person, of_nb0("can[1]"), frame(1, &[])).await.expect("the bus takes it");
    session
        .can()
        .send(&person, of_nb0("can[7]"), frame(1, &[]))
        .await
        .expect_err("the adapter has two buses");
    let acts = bench.acts().await;
    let of = |bus: &str| {
        let mut on_bus = acts.iter().filter(|act| act.args.contains(bus));
        let act = on_bus.next().expect("an act that names the bus");
        assert!(on_bus.next().is_none(), "one act for a call");
        act.outcome.clone()
    };
    assert_eq!(of("can[1]"), OutcomeOwned::Ok);
    assert!(matches!(of("can[7]"), OutcomeOwned::Failed { .. }));
    assert_eq!(acts.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn an_error_on_the_bus_is_recorded() {
    let (bench, device) = on_bus();
    let spec = RecordSpecOwned {
        sources: Some(sources("nb0", &["can[0].bus_errors"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("the errors record");
    let error = BusError {
        kind: ProtocolError::Ack,
        phase: Phase::Arbitration,
        dir: Direction::Tx,
    };
    device.buses()[0].error(Second::milli(1_u16), error);
    let tracks = recorded(&bench, tape, 1).await;
    assert_eq!(BusError::from_ww_bytes_owned(&tracks[0][0].1).expect("an error"), error);
}
