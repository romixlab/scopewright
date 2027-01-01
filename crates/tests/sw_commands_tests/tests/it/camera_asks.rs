//! Who may open a camera of the PC (CAM-4): a person by a click, and everybody else by asking a person each time. One test for
//! every command that can reach an open, and one for those that must not. The cameras are made up; no test opens a real one.

use crate::camera_records::{HandClock, on_hand};
use crate::ended::far;
use crate::record::{of_pw0, record};
use crate::resume::until;
use crate::session::refused;
use crate::{AGENT, Bench};
use eventfull_camera_in::{FakeCamera, FakeInput, FakePace};
use std::sync::Arc;
use sw_actors::{Connection, Trust};
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{
    ActorMatch, AnswerOwned, Decision, DeviceMatchOwned, Effects, GrantEnd, KeepsOwned, PolicyOwned, RoleOwned, RuleOwned, SourceRefOwned,
    cut_text,
};
use sw_camera_api::{Camera as _, CameraErrorOwned, CameraInputOwned, CameraSetUp, CameraState};
use sw_camera_in::Counted;
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_session_api::{InputBlock, InputFormat, InputMode, InputRate, Inputs as _, Session as _, Sources as _, TakeLayoutOwned, WhenBack};
use tokio::task::JoinHandle;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Millis};

/// The second camera of a test.
const DOOR: &str = "door";
/// How long the same question waits once a person refused it, in nanoseconds.
const REFUSED_FOR: i64 = 10_000_000_000;
/// The time of a reading.
const EVERY: Millis<u32> = Millis::new(100);

/// The made-up cameras of a bench, and what counts how often one is opened.
pub(crate) struct Eyes {
    pub(crate) input: FakeInput,
    pub(crate) pc: Arc<Counted>,
}

impl Eyes {
    /// Gives `cameras` to `bench` in the place of the PC's.
    pub(crate) fn of(bench: &Bench, cameras: impl IntoIterator<Item = FakeCamera>) -> Self {
        let input = FakeInput::new(cameras);
        let pc = Arc::new(Counted::new(input.clone()));
        bench.commands.use_cameras_of(pc.clone());
        Self { input, pc }
    }

    fn opens(&self) -> u32 {
        self.pc.opens().get()
    }
}

/// The camera of [FakeCamera::webcam], its frames let out by the test.
pub(crate) fn webcam() -> FakeCamera {
    FakeCamera::webcam().paced(FakePace::Stepped)
}

/// The cameras as the person reads them.
pub(crate) async fn cameras(bench: &Bench) -> Vec<CameraInputOwned> {
    let read = bench.served.camera().inputs(&Bench::person()).await.expect("a read");
    read.cameras.into_inner()
}

/// The source of the camera called `name`.
pub(crate) async fn source(bench: &Bench, name: &str) -> SourceRefOwned {
    let camera = cameras(bench).await.into_iter().find(|camera| camera.name.as_str() == name);
    camera.expect("the camera is listed").source
}

/// Waits until the camera of `source` stands so that `is_so`.
pub(crate) async fn camera_until(bench: &Bench, what: &str, source: &SourceRefOwned, is_so: impl Fn(&CameraInputOwned) -> bool) {
    until(what, async || cameras(bench).await.iter().any(|camera| camera.source == *source && is_so(camera))).await;
}

pub(crate) fn onto_tape(sources: Vec<SourceRefOwned>) -> RecordSpecOwned {
    RecordSpecOwned {
        sources: Some(MaxLen::new(sources).expect("few")),
        onto: RecordOntoOwned::Gathering,
    }
}

/// A command that names a camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Offers,
    Preview,
    Record,
    Level,
    Levels,
}

impl Way {
    const ALL: [Self; 5] = [Self::Offers, Self::Preview, Self::Record, Self::Level, Self::Levels];

    fn path(self) -> &'static str {
        match self {
            Self::Offers => "camera.ask_offers",
            Self::Preview => "camera.preview",
            Self::Record => "capture.record",
            Self::Level => "session.inputs.reading",
            Self::Levels => "session.inputs.readings",
        }
    }

    /// Whether the command opens the camera once it is allowed.
    fn opens(self) -> bool {
        !matches!(self, Self::Level | Self::Levels)
    }

    /// Calls it as `cx` for the camera of `source`, on a task of its own; whether it did what it says.
    fn call(self, bench: &Bench, cx: &CallContext, source: &SourceRefOwned) -> JoinHandle<bool> {
        let (served, cx, source) = (bench.served.clone(), *cx, source.clone());
        tokio::spawn(async move {
            match self {
                Self::Offers => served.camera().ask_offers(&cx, source).await.is_ok(),
                Self::Preview => served.camera().preview(&cx, source).await.is_ok(),
                Self::Record => served.capture().record(&cx, onto_tape(vec![source])).await.is_ok(),
                Self::Level => served.session().inputs().reading(&cx, source, EVERY).await.is_ok(),
                Self::Levels => {
                    let one = MaxLen::new(vec![source]).expect("one");
                    matches!(served.session().inputs().readings(&cx, one, EVERY, false).await, Ok(Ok(_)))
                }
            }
        })
    }
}

/// Answers the question for `way`, which must be one that no yes is kept for.
async fn answers(bench: &Bench, way: Way, answer: AnswerOwned) {
    let asked = bench.pending().await.remove(0);
    assert_eq!(asked.path.as_str(), way.path());
    assert!(matches!(asked.keeps, KeepsOwned::Not { .. }), "{way:?}: no yes is kept: {:?}", asked.keeps);
    assert!(asked.says.as_str().contains("Fake webcam"), "{way:?}: it names the camera: {:?}", asked.says);
    bench.served.actors().answer(&Bench::person(), asked.id, answer).await.expect("the person answers");
}

/// The person closes the camera of `source`.
async fn closes(bench: &Bench, source: &SourceRefOwned) {
    // one that only told its sizes is closed already
    drop(bench.served.camera().close(&Bench::person(), source.clone()).await);
    camera_until(bench, "the camera closes", source, |camera| camera.state == CameraState::Closed).await;
}

/// `cx` calls every command that names a camera: it is asked about each time, opens nothing on a no, and a yes is for one call.
/// `hand` moves the clock of `bench` over the wait that a no brings.
async fn asks_each_time((bench, hand): (&Bench, &HandClock), cx: &CallContext) {
    let eyes = Eyes::of(bench, [webcam()]);
    let source = source(bench, "Fake webcam").await;
    for way in Way::ALL {
        let before = eyes.opens();
        let call = way.call(bench, cx, &source);
        answers(bench, way, AnswerOwned::Refuse { why: cut_text("not now") }).await;
        assert!(!call.await.expect("it ends"), "{way:?} was refused");
        assert_eq!(eyes.opens(), before, "{way:?} was refused, yet it opened the camera");
        hand.advance(REFUSED_FOR);
        // the second yes is asked for as the first was
        for _ in 0..2 {
            let before = eyes.opens();
            let call = way.call(bench, cx, &source);
            let asked = bench.pending().await;
            assert_eq!((asked.len(), eyes.opens()), (1, before), "{way:?} opens nothing before the answer");
            answers(bench, way, AnswerOwned::Once).await;
            assert_eq!(call.await.expect("it ends"), way.opens(), "{way:?} was allowed");
            assert_eq!(eyes.opens() > before, way.opens(), "{way:?}");
            closes(bench, &source).await;
        }
    }
}

/// The person lets everybody do everything unasked.
async fn allow_all(bench: &Bench) {
    let all = RuleOwned {
        actor: ActorMatch::Any,
        device: DeviceMatchOwned::Any,
        effects: Effects::NAMED.iter().fold(Effects::NONE, |all, (effect, _)| all.union(*effect)),
        decision: Decision::Allow,
    };
    let policy = PolicyOwned { rules: MaxLen::new(vec![all]).expect("one rule") };
    bench.served.actors().set_policy(&Bench::person(), policy).await.expect("the person sets it");
}

#[tokio::test]
async fn an_agent_asks_each_time_it_opens_a_camera() {
    let (bench, hand) = on_hand();
    asks_each_time((&bench, &hand), &Bench::agent()).await;
}

#[tokio::test]
async fn a_rule_that_allows_everything_does_not_cover_a_camera() {
    let (bench, hand) = on_hand();
    allow_all(&bench).await;
    asks_each_time((&bench, &hand), &Bench::agent()).await;
}

#[tokio::test]
async fn an_agent_on_another_pc_asks_each_time() {
    let (bench, hand) = on_hand();
    allow_all(&bench).await;
    let far = far(&bench);
    asks_each_time((&bench, &hand), &far).await;
}

#[tokio::test]
async fn a_script_asks_each_time_also_one_the_person_trusts() {
    const SCRIPT: Connection = Connection(2);
    let (bench, hand) = on_hand();
    allow_all(&bench).await;
    let now = bench.commands.clock().now();
    let joined = bench.commands.actors().join_script(SCRIPT, Connection::LOCAL, ("tidy", Trust::Every), now);
    joined.expect("a script of the person");
    asks_each_time((&bench, &hand), &CallContext::local().with_connection(ConnectionId(SCRIPT.0))).await;
}

/// A grant and "Always" are refused as answers, or cover the one call alone: the next is asked about either way.
#[tokio::test]
async fn no_answer_covers_the_next_opening() {
    for answer in [AnswerOwned::Always, AnswerOwned::Grant { ends: GrantEnd::SessionEnd }] {
        let bench = Bench::new();
        let eyes = Eyes::of(&bench, [webcam()]);
        let source = source(&bench, "Fake webcam").await;
        let call = Way::Preview.call(&bench, &Bench::agent(), &source);
        let asked = bench.pending().await.remove(0);
        let (actors, person) = (bench.served.actors(), Bench::person());
        if actors.answer(&person, asked.id, answer).await.is_err() {
            assert_eq!(eyes.opens(), 0, "an answer that was refused opens nothing");
            actors.answer(&person, asked.id, AnswerOwned::Once).await.expect("a yes for this call");
        }
        assert!(call.await.expect("it ends"));
        closes(&bench, &source).await;
        let before = eyes.opens();
        let next = Way::Preview.call(&bench, &Bench::agent(), &source);
        answers(&bench, Way::Preview, AnswerOwned::Refuse { why: cut_text("no") }).await;
        assert!(!next.await.expect("it ends"));
        assert_eq!(eyes.opens(), before);
    }
}

#[tokio::test]
async fn a_yes_for_one_camera_does_not_open_another() {
    let bench = Bench::new();
    let eyes = Eyes::of(&bench, [webcam(), webcam().named(DOOR, "Door")]);
    let (desk, door) = (source(&bench, "Fake webcam").await, source(&bench, "Door").await);
    let calls = [
        Way::Preview.call(&bench, &Bench::agent(), &desk),
        Way::Preview.call(&bench, &Bench::agent(), &door),
    ];
    until("both are asked about", async || bench.pending().await.len() == 2).await;
    let asked = bench.pending().await;
    let of_desk = asked.iter().find(|asked| asked.says.as_str().contains("Fake webcam")).expect("asked about");
    let actors = bench.served.actors();
    actors.answer(&Bench::person(), of_desk.id, AnswerOwned::Once).await.expect("the person answers");
    let [first, second] = calls;
    assert!(first.await.expect("it ends"));
    assert!(eyes.input.is_open(FakeCamera::WEBCAM_ID));
    assert!(!eyes.input.is_open(DOOR), "nobody allowed this one");
    second.abort();
}

/// A record of a camera and a device is asked about as one of the camera is, and a no records neither.
#[tokio::test]
async fn a_camera_among_other_sources_is_asked_about() {
    let bench = Bench::new();
    let eyes = Eyes::of(&bench, [webcam()]);
    let mut sources = of_pw0(&["plug.current"]).sources.expect("named").into_inner();
    sources.push(source(&bench, "Fake webcam").await);
    let served = bench.served.clone();
    let call = tokio::spawn(async move { served.capture().record(&Bench::agent(), onto_tape(sources)).await.is_ok() });
    answers(&bench, Way::Record, AnswerOwned::Refuse { why: cut_text("no") }).await;
    assert!(!call.await.expect("it ends"));
    assert_eq!(eyes.opens(), 0);
    let recorded = bench.served.capture().recorded(&Bench::person()).await.expect("readable");
    assert!(recorded.is_empty(), "nothing records: {recorded:?}");
}

/// The person is asked nothing: the click was theirs.
#[tokio::test]
async fn the_person_opens_a_camera_unasked() {
    let bench = Bench::new();
    let eyes = Eyes::of(&bench, [webcam()]);
    let source = source(&bench, "Fake webcam").await;
    for way in [Way::Offers, Way::Preview, Way::Record] {
        assert!(way.call(&bench, &Bench::person(), &source).await.expect("it ends"), "{way:?}");
        assert!(eyes.opens() > 0);
        closes(&bench, &source).await;
    }
}

/// Every other command that takes an input, given the camera, and each that lists inputs.
#[tokio::test]
async fn no_other_command_opens_a_camera() {
    let bench = Bench::new();
    let eyes = Eyes::of(&bench, [webcam()]);
    let of = source(&bench, "Fake webcam").await;
    let (person, session) = (Bench::person(), bench.served.session());
    let (inputs, sources, camera) = (session.inputs(), session.sources(), bench.served.camera());
    let format = InputFormat {
        rate: InputRate::new(48_000_000),
        bits: Some(Count::new(16)),
        block: InputBlock::Default,
    };
    // refused or not, nothing opens
    drop(inputs.list(&person).await);
    drop(sources.list(&person).await);
    drop(sources.missing(&person).await);
    drop(inputs.set_format(&person, of.clone(), format).await);
    drop(inputs.set_mode(&person, of.clone(), InputMode::Shared).await);
    drop(inputs.ask_rates(&person, of.clone()).await);
    drop(sources.lay_out(&person, of.clone(), TakeLayoutOwned::default()).await);
    drop(inputs.when_back(&person, of.clone(), WhenBack::Resume).await);
    drop(inputs.reading(&person, of.clone(), EVERY).await);
    let one = MaxLen::new(vec![of.clone()]).expect("one");
    drop(inputs.readings(&person, one, EVERY, true).await);
    drop(camera.inputs(&person).await);
    let set_up = CameraSetUp { rate: Some(15_000), ..CameraSetUp::default() };
    camera.set_up(&person, of.clone(), set_up).await.expect("it is closed");
    drop(camera.end_preview(&person, of.clone()).await);
    drop(camera.close(&person, of.clone()).await);
    // everything there is, which means the devices
    record(&bench, RecordSpecOwned { sources: None, onto: RecordOntoOwned::Gathering })
        .await
        .expect("the device has streams");
    drop(inputs.list(&person).await);
    assert_eq!(eyes.opens(), 0);
    let recorded = bench.served.capture().recorded(&person).await.expect("readable");
    assert!(!recorded.contains(&of), "a camera records only when it is named");
    assert_eq!(cameras(&bench).await[0].set_up, set_up, "kept for the next opening");
}

/// The camera another project records is closed by the person alone.
#[tokio::test]
async fn an_agent_does_not_close_the_camera_of_another_project() {
    let bench = Bench::new();
    let _eyes = Eyes::of(&bench, [webcam()]);
    let of = source(&bench, "Fake webcam").await;
    crate::moved::second_session(&bench).await;
    bench
        .served
        .capture()
        .record(&Bench::person(), onto_tape(vec![of.clone()]))
        .await
        .expect("the person records");
    camera_until(&bench, "it records", &of, |camera| camera.state == CameraState::Recording).await;
    let agents = CallContext::local().with_connection(ConnectionId(AGENT.0));
    let closed = bench.served.camera().close(&agents, of.clone()).await;
    assert!(matches!(refused(closed), Some(CameraErrorOwned::Refused { .. })));
    assert_eq!(cameras(&bench).await[0].state, CameraState::Recording);
    closes(&bench, &of).await;
}

/// The role of a camera is made from its id, so one that names a camera nobody has opens nothing.
#[tokio::test]
async fn a_camera_that_is_not_there_is_told() {
    let bench = Bench::new();
    let eyes = Eyes::of(&bench, [webcam()]);
    let mut of = source(&bench, "Fake webcam").await;
    of.role = RoleOwned(MaxLen::new("camera-00000000".to_owned()).expect("short"));
    let previewed = bench.served.camera().preview(&Bench::person(), of).await;
    assert_eq!(refused(previewed), Some(CameraErrorOwned::NoSuchCamera));
    assert_eq!(eyes.opens(), 0);
}
