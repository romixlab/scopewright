//! CAN frames on a timer (CAN-7), against the fake adapter: their rhythm, all that ends them, a queue that is full, and
//! the limits. The time is the test's: it goes on only where a test says so.

use crate::project::at;
use crate::record::sources;
use crate::{AGENT, Bench};
use std::sync::Arc;
use std::time::Duration;
use sw_actors::{Connection, Joining};
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{ActViewOwned, ActorKind, Face, LimitError, LookupError, OutcomeOwned, SessionTime, SourceRefOwned};
use sw_fake_can_bus::FakeCanBus;
use sw_session_api::{
    CAN_EVERY_MAX, CAN_EVERY_MIN, CAN_TIMERS_LISTED_MAX, CAN_TIMERS_MAX, Can as _, CanTimerId, CanTimerOwned, Project as _, Session as _,
    SessionError,
};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_can_bus::{CanId, FrameKind, FrameOwned};
use ww_si::{Millis, Nanos};

/// How often a test lets everything run that has something to do.
const TURNS: usize = 200;

/// `bench` with a CAN adapter as `nb0`.
fn with_bus(bench: Bench) -> (Bench, Arc<FakeCanBus>) {
    let device = adapter(&bench, "nb0");
    (bench, device)
}

/// A new CAN adapter mounted as `role`.
fn adapter(bench: &Bench, role: &str) -> Arc<FakeCanBus> {
    let device = Arc::new(FakeCanBus::new());
    bench.commands.mount(role, device.clone()).expect("a role");
    device
}

/// The bus `path` of the adapter under `role`.
fn bus(role: &str, path: &str) -> SourceRefOwned {
    sources(role, &[path]).into_inner().remove(0)
}

fn frame(id: u16) -> FrameOwned {
    FrameOwned {
        id: CanId::standard(id).expect("11 bits"),
        kind: FrameKind::Data,
        data: MaxLen::new(vec![1, 2]).expect("short"),
    }
}

/// Has the frame `id` sent on `bus` every `every` as the caller of `cx`.
async fn start_on(
    bench: &Bench,
    cx: &CallContext,
    bus: SourceRefOwned,
    id: u16,
    every: Millis<u32>,
) -> Result<CanTimerId, CallError<SessionError>> {
    bench.served.session().can().send_every(cx, bus, frame(id), every).await
}

/// Has the frame `id` sent on the first bus every `every` ms as the person, its first send done.
async fn start(bench: &Bench, id: u16, every: u32) -> CanTimerId {
    let begun = start_on(bench, &Bench::person(), bus("nb0", "can[0]"), id, Millis::new(every)).await;
    turns().await;
    begun.expect("the timer starts")
}

/// [start] every 100 ms as the agent, which the person lets.
async fn start_as_agent(bench: &Bench, id: u16) -> CanTimerId {
    let served = bench.served.clone();
    let call = tokio::spawn(async move {
        let session = served.session();
        session.can().send_every(&Bench::agent(), bus("nb0", "can[0]"), frame(id), Millis::new(100)).await
    });
    assert_eq!(bench.pending().await[0].path.as_str(), "session.can.send_every");
    bench.approve_next().await;
    let begun = call.await.expect("the task ends").expect("the person said yes");
    turns().await;
    begun
}

async fn sending(bench: &Bench) -> Vec<CanTimerOwned> {
    bench.served.session().can().sending(&Bench::person()).await.expect("listed").into_inner()
}

/// How often the one timer was sent and missed.
async fn counts(bench: &Bench) -> (u64, u64) {
    let timers = sending(bench).await;
    let [timer] = timers.as_slice() else {
        panic!("one timer: {timers:?}")
    };
    (timer.sent.get(), timer.missed.get())
}

/// The identifiers of the frames the first bus was given, oldest first.
fn sent(device: &FakeCanBus) -> Vec<CanId> {
    device.buses()[0].sent().into_iter().map(|sent| sent.frame.id).collect()
}

async fn passes(millis: u64) {
    tokio::time::advance(Duration::from_millis(millis)).await;
    turns().await;
}

/// Lets everything run that has something to do now.
async fn turns() {
    for _ in 0..TURNS {
        tokio::task::yield_now().await;
    }
}

/// Asserts that `device` gets no frame more, that nothing is listed, and that no bus was asked to change.
async fn assert_over(bench: &Bench, device: &FakeCanBus) {
    let before = sent(device).len();
    assert!(sending(bench).await.is_empty(), "no timer is left");
    for _ in 0..5 {
        passes(100).await;
    }
    assert_eq!(sent(device).len(), before, "nothing is sent any more");
    assert_unchanged(device);
}

#[track_caller]
fn assert_unchanged(device: &FakeCanBus) {
    let asked = device.buses().iter().map(|bus| bus.changes_asked()).sum::<usize>();
    assert_eq!(asked, 0, "sending changes nothing of a bus");
}

#[tokio::test(start_paused = true)]
async fn a_frame_is_sent_at_once_and_then_on_its_time() {
    let (bench, device) = with_bus(Bench::new());
    let id = start(&bench, 7, 100).await;
    assert_eq!(sent(&device).len(), 1, "the first at once");
    passes(99).await;
    assert_eq!(sent(&device).len(), 1, "nothing between");
    passes(1).await;
    assert_eq!(sent(&device).len(), 2);
    passes(100).await;
    assert_eq!(
        device.buses()[0].sent().into_iter().map(|sent| sent.frame).collect::<Vec<_>>(),
        [frame(7), frame(7), frame(7)]
    );
    let timers = sending(&bench).await;
    let [timer] = timers.as_slice() else {
        panic!("one timer: {timers:?}")
    };
    assert_eq!((timer.id, timer.by, timer.every), (id, Bench::person_id(), Millis::new(100)));
    assert_eq!((&timer.bus, &timer.frame), (&bus("nb0", "can[0]"), &frame(7)));
    assert_eq!((timer.sent.get(), timer.missed.get()), (3, 0));
    assert!(device.buses()[1].sent().is_empty(), "the other bus gets none");
    assert_unchanged(&device);
}

#[tokio::test(start_paused = true)]
async fn a_late_timer_sends_one_frame_and_no_burst() {
    let (bench, device) = with_bus(Bench::new());
    start(&bench, 7, 100).await;
    // the PC sleeps through 100, 200 and 300 ms
    passes(350).await;
    assert_eq!(sent(&device).len(), 2);
    assert_eq!(counts(&bench).await, (2, 2));
    passes(50).await;
    assert_eq!(counts(&bench).await, (3, 2), "the next one is on the grid");
    assert_unchanged(&device);
}

#[tokio::test(start_paused = true)]
async fn while_the_queue_is_full_the_times_are_missed_and_not_made_up() {
    let (bench, device) = with_bus(Bench::new());
    let first = &device.buses()[0];
    first.set_full(true);
    start(&bench, 7, 100).await;
    assert_eq!(counts(&bench).await, (0, 0), "the first one waits");
    for _ in 0..3 {
        passes(100).await;
    }
    assert_eq!(counts(&bench).await, (0, 3), "told while it waits");
    passes(50).await;
    first.set_full(false);
    turns().await;
    assert_eq!(sent(&device).len(), 1, "the one that waited, no burst");
    assert_eq!(counts(&bench).await, (1, 3), "and none is counted twice");
    passes(50).await;
    assert_eq!(counts(&bench).await, (2, 3), "it goes on on its grid");
    assert_unchanged(&device);
}

#[tokio::test(start_paused = true)]
async fn a_stopped_timer_sends_no_more_and_the_others_go_on() {
    let (bench, device) = with_bus(Bench::new());
    let (one, other) = (start(&bench, 1, 100).await, start(&bench, 2, 100).await);
    assert_ne!(one, other);
    let (session, person) = (bench.served.session(), Bench::person());
    session.can().stop_sending(&person, one).await.expect("it runs");
    assert_eq!(sending(&bench).await.iter().map(|timer| timer.id).collect::<Vec<_>>(), [other]);
    passes(100).await;
    assert_eq!(sent(&device), [1, 2, 2].map(|id| frame(id).id));
    let again = session.can().stop_sending(&person, one).await;
    assert!(matches!(again, Err(CallError::Api(SessionError::UnknownJob))), "{again:?}");
    session.can().stop_sending(&person, other).await.expect("it runs");
    assert_over(&bench, &device).await;
    assert_ne!(start(&bench, 3, 100).await, one, "no number is given twice");
}

#[tokio::test(start_paused = true)]
async fn a_send_that_waits_ends_with_its_timer() {
    let (bench, device) = with_bus(Bench::new());
    let first = &device.buses()[0];
    first.set_full(true);
    let id = start(&bench, 7, 100).await;
    bench.served.session().can().stop_sending(&Bench::person(), id).await.expect("it runs");
    first.set_full(false);
    turns().await;
    assert!(sent(&device).is_empty(), "stopped");

    first.set_full(true);
    start_as_agent(&bench, 8).await;
    bench.commands.actors().leave(AGENT);
    first.set_full(false);
    turns().await;
    assert!(sent(&device).is_empty(), "its caller left");
    assert_over(&bench, &device).await;
}

#[tokio::test(start_paused = true)]
async fn an_agent_is_asked_once_and_its_timer_ends_as_it_leaves() {
    let (bench, device) = with_bus(Bench::new());
    start_as_agent(&bench, 7).await;
    passes(100).await;
    assert_eq!(sent(&device).len(), 2, "the second one asks nobody");
    assert_eq!(sending(&bench).await[0].by, Bench::agent_id());
    let filter = ApprovalFilter { actor: None, pending: false };
    let approvals = bench.served.actors().approvals(&Bench::person(), filter).await;
    assert_eq!(approvals.expect("readable").len(), 1, "one question, however often it is sent");
    let acts = acts(&bench).await;
    let [begun] = acts.as_slice() else {
        panic!("one act, however often it is sent: {acts:?}")
    };
    assert_eq!((begun.path.as_str(), &begun.outcome), (EVERY, &OutcomeOwned::Ok));
    assert_eq!((begun.actor, begun.approver), (Bench::agent_id(), Some(Bench::person_id())));

    bench.commands.actors().leave(AGENT);
    // the next caller gets the number of the connection, not the timer
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let now = SessionTime::new(Nanos::new(100_000_000));
    bench.commands.actors().join(AGENT, &joining, now).expect("another agent joins");
    assert_over(&bench, &device).await;
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_is_stopped_sends_no_more_and_starts_none_as_it_goes_on() {
    let (bench, device) = with_bus(Bench::new());
    start_as_agent(&bench, 7).await;
    let actors = bench.commands.actors();
    actors.stop(Connection::LOCAL, Some(Bench::agent_id())).expect("the person stops it");
    assert_over(&bench, &device).await;
    actors.resume(Connection::LOCAL, Bench::agent_id()).expect("the person lets it go on");
    assert_over(&bench, &device).await;
}

#[tokio::test(start_paused = true)]
async fn a_device_that_comes_back_gets_nothing() {
    let (bench, device) = with_bus(Bench::new());
    start(&bench, 7, 100).await;
    bench.commands.unmount("nb0");
    // back before the next time: the timer must not take it for the one it had
    let back = adapter(&bench, "nb0");
    assert_over(&bench, &back).await;
    assert!(sent(&back).is_empty());
    assert_eq!(sent(&device).len(), 1);
    start(&bench, 7, 100).await;
    assert_eq!(sent(&back).len(), 1, "it can be started again");
}

#[tokio::test(start_paused = true)]
async fn a_project_that_closes_ends_its_timers() {
    let (bench, device) = with_bus(Bench::on_files());
    start(&bench, 7, 100).await;
    let (session, person) = (bench.served.session(), Bench::person());
    let file = bench.root.path().join("bus.wwt");
    session.project().save_as(&person, at(&file)).await.expect("saved");
    passes(100).await;
    assert_eq!(counts(&bench).await, (2, 0), "a save ends nothing");
    session.project().close(&person).await.expect("nothing to save");
    assert_over(&bench, &device).await;
    session.open(&person, at(&file)).await.expect("opened");
    assert_over(&bench, &device).await;
}

#[tokio::test(start_paused = true)]
async fn a_quit_ends_every_timer() {
    let (bench, device) = with_bus(Bench::new());
    start(&bench, 7, 100).await;
    bench.commands.quit();
    let before = sent(&device).len();
    passes(100).await;
    assert_eq!(sent(&device).len(), before);
    assert_unchanged(&device);
}

#[tokio::test(start_paused = true)]
async fn a_time_or_a_frame_no_bus_takes_is_refused() {
    let (bench, device) = with_bus(Bench::new());
    let person = Bench::person();
    for every in [CAN_EVERY_MIN.get() - 1, CAN_EVERY_MAX.get() + 1] {
        let refused = start_on(&bench, &person, bus("nb0", "can[0]"), 1, Millis::new(every)).await;
        let refused = refused.expect_err("outside the limits").to_string();
        assert!(refused.contains("1 ms to 1 h"), "{refused}");
    }
    let long = FrameOwned { data: MaxLen::new(vec![0; 9]).expect("short"), ..frame(1) };
    let session = bench.served.session();
    let long = session.can().send_every(&person, bus("nb0", "can[0]"), long, CAN_EVERY_MAX).await;
    let long = long.expect_err("nine bytes are no classic frame").to_string();
    assert!(long.contains("at most 8 bytes"), "{long}");
    start_on(&bench, &person, bus("nb7", "can[0]"), 1, CAN_EVERY_MAX).await.expect_err("no such role");
    let nowhere = start_on(&bench, &person, bus("nb0", "can[7]"), 1, CAN_EVERY_MAX).await;
    assert!(
        matches!(nowhere, Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownSource }))),
        "the adapter has two buses: {nowhere:?}"
    );
    assert_over(&bench, &device).await;
    assert!(sent(&device).is_empty());

    for every in [CAN_EVERY_MIN, CAN_EVERY_MAX] {
        start_on(&bench, &person, bus("nb0", "can[0]"), 1, every).await.expect("a limit itself is allowed");
    }
}

/// The command that starts a timer.
const EVERY: &str = "session.can.send_every";

/// Every act on the Who track, the oldest first.
async fn acts(bench: &Bench) -> Vec<ActViewOwned> {
    let mut acts = bench.acts().await;
    acts.sort_by_key(|act| act.span.start);
    acts
}

/// The two acts of a timer: of its start and of its end. Both are of the first bus of `nb0`.
async fn start_and_end(bench: &Bench) -> [ActViewOwned; 2] {
    let acts = acts(bench).await;
    let acts: [ActViewOwned; 2] = acts.try_into().expect("an act for the start and one for the end, none for a frame");
    for act in &acts {
        assert_eq!(act.role.as_ref().map(|role| role.0.as_str()), Some("nb0"));
        assert!(act.args.contains("can[0]"), "the act names the bus: {:?}", act.args);
    }
    acts
}

#[tokio::test(start_paused = true)]
async fn a_timer_leaves_an_act_as_it_starts_and_one_as_it_is_stopped() {
    let (bench, _device) = with_bus(Bench::new());
    let id = start_as_agent(&bench, 7).await;
    for _ in 0..3 {
        passes(100).await;
    }
    let session = bench.served.session();
    session.can().stop_sending(&Bench::person(), id).await.expect("it runs");
    passes(100).await;
    let [begun, ended] = start_and_end(&bench).await;
    assert_eq!((begun.path.as_str(), begun.actor), (EVERY, Bench::agent_id()));
    assert!(begun.args.contains("100"), "the time between two sends: {:?}", begun.args);
    assert!(begun.args.contains("frame"), "what is sent: {:?}", begun.args);
    // it is the act of who stopped it, not of who started it
    assert_eq!((ended.path.as_str(), ended.actor), ("session.can.stop_sending", Bench::person_id()));
    assert_eq!((&begun.outcome, &ended.outcome), (&OutcomeOwned::Ok, &OutcomeOwned::Ok));
    assert!(ended.args.contains("\"sent\":4"), "how often it was sent: {:?}", ended.args);

    session.can().stop_sending(&Bench::person(), id).await.expect_err("it ended");
    assert_eq!(acts(&bench).await.len(), 2, "a stop that ends nothing leaves no act");
}

#[tokio::test(start_paused = true)]
async fn a_timer_whose_caller_leaves_ends_with_an_act_of_the_caller() {
    let (bench, _device) = with_bus(Bench::new());
    start_as_agent(&bench, 7).await;
    passes(150).await;
    bench.commands.actors().leave(AGENT);
    passes(500).await;
    let [begun, ended] = start_and_end(&bench).await;
    assert_eq!((begun.actor, ended.actor), (Bench::agent_id(), Bench::agent_id()));
    assert_eq!((ended.path.as_str(), &ended.outcome), (EVERY, &OutcomeOwned::Cancelled));
    assert!(ended.span.start > begun.span.start, "the end is told when it was");
}

#[tokio::test(start_paused = true)]
async fn a_timer_whose_device_leaves_ends_with_an_act_that_failed() {
    let (bench, _device) = with_bus(Bench::new());
    start(&bench, 7, 100).await;
    passes(150).await;
    bench.commands.unmount("nb0");
    passes(500).await;
    let [_, ended] = start_and_end(&bench).await;
    assert_eq!((ended.path.as_str(), ended.actor), (EVERY, Bench::person_id()));
    let OutcomeOwned::Failed { error } = &ended.outcome else {
        panic!("it ended for a fault: {:?}", ended.outcome)
    };
    assert!(error.contains("the device left"), "{error:?}");
}

#[tokio::test(start_paused = true)]
async fn a_timer_that_does_not_start_leaves_one_act() {
    let (bench, _device) = with_bus(Bench::new());
    let nowhere = start_on(&bench, &Bench::person(), bus("nb0", "can[7]"), 1, CAN_EVERY_MAX).await;
    nowhere.expect_err("the adapter has two buses");
    let acts = acts(&bench).await;
    let [refused] = acts.as_slice() else {
        panic!("one act and no end: {acts:?}")
    };
    assert_eq!(refused.path.as_str(), EVERY);
    assert!(matches!(refused.outcome, OutcomeOwned::Failed { .. }), "{:?}", refused.outcome);
}

/// Whether `answer` is refused as more than `max`.
fn is_too_many(answer: &Result<CanTimerId, CallError<SessionError>>, max: usize) -> bool {
    let limit = u32::try_from(max).expect("a small limit");
    matches!(answer, Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } })) if *max == limit)
}

#[tokio::test(start_paused = true)]
async fn a_bus_and_the_app_have_only_so_many_timers() {
    let bench = Bench::new();
    let person = Bench::person();
    let buses: Vec<_> = ["nb0", "nb1", "nb2"]
        .into_iter()
        .flat_map(|role| {
            adapter(&bench, role);
            [bus(role, "can[0]"), bus(role, "can[1]")]
        })
        .collect();
    let full = CAN_TIMERS_LISTED_MAX / CAN_TIMERS_MAX;
    let mut last = None;
    for bus in &buses[..full] {
        for _ in 0..CAN_TIMERS_MAX {
            last = Some(start_on(&bench, &person, bus.clone(), 1, CAN_EVERY_MAX).await.expect("there is room"));
        }
        let more = start_on(&bench, &person, bus.clone(), 1, CAN_EVERY_MAX).await;
        assert!(is_too_many(&more, CAN_TIMERS_MAX), "{more:?}");
    }
    let more = start_on(&bench, &person, buses[full].clone(), 1, CAN_EVERY_MAX).await;
    assert!(is_too_many(&more, CAN_TIMERS_LISTED_MAX), "{more:?}");
    assert_eq!(sending(&bench).await.len(), CAN_TIMERS_LISTED_MAX, "all are listed");
    let last = last.expect("some started");
    bench.served.session().can().stop_sending(&person, last).await.expect("it runs");
    start_on(&bench, &person, buses[full].clone(), 1, CAN_EVERY_MAX).await.expect("it left its room");
}
