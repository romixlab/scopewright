//! A recording whose device leaves goes on once the same device is back (TL-4), and records no other in its place.

use crate::Bench;
use crate::hub::{key, plug, role};
use crate::record::{TURNS_MAX, gaps, of_pw0, record, recorded, sources};
use futures_lite::StreamExt as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::TapeRun;
use sw_capture_api::{Capture as _, CaptureState, RecordOntoOwned, RecordSpecOwned};
use sw_devices_api::Hub as _;
use sw_fake_device::{FakeNumbers, FakePortwright, Refusing, TICKS};
use sw_session_api::{InputState, InputStuckOwned, Inputs as _, JobStateOwned, Jobs as _, Session as _};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;

/// A Portwright back with other firmware.
struct Reflashed {
    inner: FakePortwright,
    /// The hash of the API it says it serves.
    hash: Vec<u8>,
    /// Why it opens no stream, if it opens none.
    refuses: Option<&'static str>,
    /// How many streams it was asked for.
    asked: AtomicUsize,
}

impl Reflashed {
    fn new(hash: &[u8], refuses: Option<&'static str>) -> Arc<Self> {
        Arc::new(Self {
            inner: FakePortwright::new(),
            hash: hash.to_vec(),
            refuses,
            asked: AtomicUsize::new(0),
        })
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::Relaxed)
    }
}

impl ByPath for Reflashed {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.inner.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        if matches!(op, PathOp::Open(_)) {
            self.asked.fetch_add(1, Ordering::Relaxed);
            if let Some(why) = self.refuses {
                return Box::pin(async move { Err(Error::internal(why)) });
            }
        }
        self.inner.request(cx, path, op)
    }
}

impl MountBackend for Reflashed {
    fn presence(&self) -> MountPresenceOwned {
        let mut presence = self.inner.presence();
        if let MountPresenceOwned::Up { hash, .. } = &mut presence {
            hash.no_docs.hash.clone_from(&self.hash);
        }
        presence
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        Box::pin(futures_lite::stream::once(Ok(self.presence())).chain(futures_lite::stream::pending()))
    }
}

/// Lets the recorder run as long as a test waits for an item, and then tells how many the run `at` holds.
async fn settled(bench: &Bench, at: TapeRun) -> usize {
    for _ in 0..TURNS_MAX {
        tokio::task::yield_now().await;
    }
    recorded(bench, at, 0).await.iter().map(Vec::len).sum()
}

#[tokio::test(start_paused = true)]
async fn a_stream_goes_on_after_its_device_was_away() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    tokio::time::advance(Duration::from_millis(5)).await;
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;

    bench.commands.unmount("pw0");
    assert_eq!(settled(&bench, tape).await, 1, "nothing comes while the device is away");
    tokio::time::advance(Duration::from_millis(20)).await;
    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");
    let tracks = recorded(&bench, tape, 2).await;

    assert_eq!(tracks.len(), 1, "it goes on on its own track");
    let starts: Vec<i64> = tracks[0].iter().map(|(at, _)| *at).collect();
    assert_eq!(starts, [5_000_000, 25_000_000]);
    let lost = gaps(&bench, tape);
    let [(from, to)] = lost[0][..] else { panic!("one gap: {lost:?}") };
    assert!((5_000_000..25_000_000).contains(&from), "the gap starts after the last item: {from}");
    assert_eq!(to, 25_000_000, "and ends at the first that came again");
}

#[tokio::test(start_paused = true)]
async fn a_connection_replaced_at_once_is_recorded_on() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");
    recorded(&bench, tape, 2).await;
    bench.device.consoles()[0].receive("late");
    assert_eq!(settled(&bench, tape).await, 2, "the old connection is not listened to");
}

#[tokio::test(start_paused = true)]
async fn a_stop_while_the_device_is_away_ends_the_recording() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    bench.commands.unmount("pw0");
    settled(&bench, tape).await;

    let capture = bench.served.capture();
    capture.stop(&Bench::person(), None).await.expect("it still records");
    assert_eq!(capture.state(&Bench::person()).await.expect("readable"), CaptureState::Idle);
    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");
    assert_eq!(settled(&bench, tape).await, 1, "the device's return starts nothing");
}

#[tokio::test(start_paused = true)]
async fn another_device_under_the_role_is_not_recorded() {
    let bench = Bench::new();
    let (a, first) = plug(&bench, "A");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.connect(&cx, role("portwright0")).await.expect("A has it");
    let spec = RecordSpecOwned {
        sources: Some(sources("portwright0", &["console[0].received"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("a tape");
    first.consoles()[0].receive("mine");
    recorded(&bench, tape, 1).await;

    bench.hub.unplug(&a);
    let (b, second) = plug(&bench, "B");
    hub.bind(&cx, role("portwright0"), key(&b)).await.expect("of its product");
    hub.connect(&cx, role("portwright0")).await.expect("B has it");
    second.consoles()[0].receive("other");
    assert_eq!(settled(&bench, tape).await, 1, "the track is A's");
}

#[tokio::test(start_paused = true)]
async fn a_device_back_with_another_api_is_not_recorded_on() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    bench.commands.unmount("pw0");
    settled(&bench, tape).await;

    let other = Reflashed::new(&[7; 8], None);
    bench.commands.mount("pw0", other.clone()).expect("pw0 is a role");
    other.inner.consoles()[0].receive("other");
    assert_eq!(settled(&bench, tape).await, 1, "a path may mean another stream there");
    assert_eq!(other.asked(), 0, "nor is it asked for one");

    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");
    recorded(&bench, tape, 2).await;
}

#[tokio::test(start_paused = true)]
async fn a_stream_that_does_not_open_again_says_why() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    bench.commands.unmount("pw0");
    settled(&bench, tape).await;

    let refusing = Reflashed::new(&[], Some("the console is off"));
    bench.commands.mount("pw0", refusing.clone()).expect("pw0 is a role");
    let session = bench.served.session();
    for nth in 1..=5 {
        settled(&bench, tape).await;
        assert_eq!(refusing.asked(), nth, "a try each second");
        let jobs = session.jobs().list(&Bench::person()).await.expect("listed");
        assert_eq!(jobs.is_empty(), nth < 5, "the reason comes with the last try");
        tokio::time::advance(Duration::from_secs(1)).await;
    }
    settled(&bench, tape).await;
    assert_eq!(refusing.asked(), 5, "then it waits for the device to come again");

    let jobs = session.jobs().list(&Bench::person()).await.expect("listed");
    let [job] = &jobs[..] else { panic!("one job: {jobs:?}") };
    assert_eq!(job.path.as_str(), "capture.record");
    let JobStateOwned::Failed { error } = &job.state else {
        panic!("it failed: {job:?}")
    };
    let why = error.as_str();
    assert!(why.starts_with("pw0 is back, but console[0].received did not open in 5 tries: "), "{why}");
    assert!(why.contains("the console is off"), "{why}");

    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");
    recorded(&bench, tape, 2).await;
}

#[tokio::test(start_paused = true)]
async fn a_stream_the_device_ended_itself_is_not_opened_again() {
    let bench = Bench::new();
    bench.commands.mount("nb0", Arc::new(FakeNumbers::new())).expect("nb0 is a role");
    let spec = RecordSpecOwned {
        sources: Some(sources("nb0", &["burst"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("a tape");
    let ticks = usize::try_from(TICKS).expect("a few ticks");
    assert_eq!(settled(&bench, tape).await, ticks, "its items came once: the device stayed");
}

/// Where the input of the console stands, and why its recording did not go on, as `session.inputs.list` tells it.
async fn told(bench: &Bench) -> (InputState, Option<InputStuckOwned>) {
    let session = bench.served.session();
    let inputs = session.inputs().list(&Bench::person()).await.expect("listed");
    let is_console = |path: &str| path == "console[0].received";
    let input = inputs
        .iter()
        .find(|input| input.source.role.0.as_str() == "pw0" && is_console(input.source.path.as_str()));
    let input = input.expect("the console is an input");
    (input.state, input.stuck.clone())
}

/// Asks that the recording of the console goes on; whether the session takes it.
async fn record_on(bench: &Bench) -> bool {
    let source = sources("pw0", &["console[0].received"]).into_inner().remove(0);
    bench.served.session().inputs().record_on(&Bench::person(), source).await.is_ok()
}

/// Lets the recorder of `tape` do its tries, one a second.
async fn tries(bench: &Bench, tape: TapeRun) {
    for _ in 0..5 {
        settled(bench, tape).await;
        tokio::time::advance(Duration::from_secs(1)).await;
    }
    settled(bench, tape).await;
}

/// A recording of the console whose device went and is back as one that opens no stream, its tries over.
async fn given_up(bench: &Bench) -> (TapeRun, Arc<FakePortwright>, Arc<Refusing<FakePortwright>>) {
    let tape = record(bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(bench, tape, 1).await;
    assert!(!record_on(bench).await, "it records");
    bench.commands.unmount("pw0");
    settled(bench, tape).await;
    assert_eq!(told(bench).await, (InputState::Waiting, None), "its device is away");
    assert!(!record_on(bench).await, "it goes on by itself");

    let back = Arc::new(FakePortwright::new());
    let refusing = Arc::new(Refusing::new(back.clone(), "the console is off"));
    bench.commands.mount("pw0", refusing.clone()).expect("pw0 is a role");
    tries(bench, tape).await;
    (tape, back, refusing)
}

#[tokio::test(start_paused = true)]
async fn a_recording_that_did_not_go_on_is_told_and_goes_on_when_asked() {
    let bench = Bench::new();
    let (tape, back, refusing) = given_up(&bench).await;
    let (state, stuck) = told(&bench).await;
    assert_eq!(state, InputState::Waiting);
    let first = stuck.expect("it did not go on");
    let why = first.why.as_str();
    assert!(why.starts_with("pw0 is back, but console[0].received did not open in 5 tries: "), "{why}");
    assert!(why.contains("the console is off"), "{why}");
    assert!(!first.is_trying);

    assert!(record_on(&bench).await, "it is tried again");
    assert!(told(&bench).await.1.expect("not on yet").is_trying);
    assert!(record_on(&bench).await, "asked twice, it is tried once");
    tries(&bench, tape).await;
    let again = told(&bench).await.1.expect("still refused");
    assert!(!again.is_trying, "its tries are over");
    assert!(again.at > first.at, "the last try failed later");

    refusing.allow();
    assert!(record_on(&bench).await, "it is tried again");
    settled(&bench, tape).await;
    back.consoles()[0].receive("again");
    let tracks = recorded(&bench, tape, 2).await;
    assert_eq!(tracks.len(), 1, "it goes on on its own track");
    assert_eq!(told(&bench).await, (InputState::Recording, None));
}

#[tokio::test(start_paused = true)]
async fn a_recording_that_did_not_go_on_waits_again_once_its_device_leaves() {
    let bench = Bench::new();
    let (tape, ..) = given_up(&bench).await;
    assert!(told(&bench).await.1.is_some(), "it did not go on");
    bench.commands.unmount("pw0");
    settled(&bench, tape).await;
    assert_eq!(told(&bench).await, (InputState::Waiting, None), "it waits for its device");
    assert!(!record_on(&bench).await, "nothing is there to try");

    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");
    recorded(&bench, tape, 2).await;
}
