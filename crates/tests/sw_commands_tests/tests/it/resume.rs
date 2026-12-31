//! A recording whose device was unplugged goes on by itself once it is back (REC-19), on the same tracks: a sound card
//! in its next take, a device's stream on its lane. Until then the input waits, and the wait can be stopped.

use crate::Bench;
use crate::hub::{key, plug, role};
use crate::record::{of_pw0, record, recorded, sources};
use eventfull_audio_in::{
    AudioInput, CaptureStream, Captured, Container, EndpointOwned, FakeEndpoint, FakeInput, FakePace, FakeStream, Format, Period,
    ProbeOwned, RefusalOwned, StateOwned, StreamInfoOwned, UMC202HD_ID,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SourceRefOwned, TapeRun};
use sw_capture::TrackId;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture_api::{Capture as _, CaptureState, RecordOntoOwned, RecordSpecOwned};
use sw_devices::{SOUND_KEY_PREFIX, SoundPort};
use sw_devices_api::{Hub as _, HubError};
use sw_fake_device::FakePortwright;
use sw_session_api::{InputState, Inputs as _, Project as _, RunKind, Session as _, Sources as _, Tapes as _, WhenBack};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The role the card is bound to.
const ROLE: &str = "mic0";

/// Longest a test waits for what must come: a card that is back is tried once a second.
const COMES_WITHIN: Duration = Duration::from_secs(30);

/// How often a test looks whether it came.
const LOOK_EVERY: Duration = Duration::from_millis(5);

/// Blocks of a card let out at once, more than the half second of sound after which a take tells its length again.
const BLOCKS: u64 = 60;

/// Waits until `came`, called `what`.
pub(crate) async fn until(what: &str, mut came: impl AsyncFnMut() -> bool) {
    let looks = async {
        while !came().await {
            tokio::time::sleep(LOOK_EVERY).await;
        }
    };
    assert!(tokio::time::timeout(COMES_WITHIN, looks).await.is_ok(), "never came: {what}");
}

/// The key of the bench's card.
fn card_key() -> String {
    format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")
}

/// `input` as the sound cards of the bench's hub, its card bound to [ROLE].
async fn plugged<I>(bench: &Bench, input: Arc<I>)
where
    I: AudioInput + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    bench.commands.use_hub(Arc::new(SoundPort::new(bench.hub.clone(), input)));
    let (hub, cx) = (bench.served.hub(), Bench::person());
    hub.bind(&cx, role(ROLE), key(&card_key())).await.expect("the card is found");
    hub.connect(&cx, role(ROLE)).await.expect("bound");
}

/// A card whose blocks the test lets out, under [ROLE].
async fn card(bench: &Bench) -> Arc<FakeInput> {
    let input = Arc::new(FakeInput::new(FakeEndpoint::umc202hd().paced(FakePace::Stepped)));
    plugged(bench, Arc::clone(&input)).await;
    input
}

/// The card's samples as a source.
fn samples() -> SourceRefOwned {
    sources(ROLE, &["samples"]).remove(0)
}

/// Where the input `source` stands; `None` for one that is not listed.
pub(crate) async fn stands(bench: &Bench, source: &SourceRefOwned) -> Option<InputState> {
    let inputs = bench.served.session().inputs().list(&Bench::person()).await.expect("listed");
    inputs.iter().find(|input| input.source == *source).map(|input| input.state)
}

/// What happens when the device of `source` is back.
async fn when_back(bench: &Bench, source: &SourceRefOwned) -> Option<WhenBack> {
    let inputs = bench.served.session().inputs().list(&Bench::person()).await.expect("listed");
    inputs.iter().find(|input| input.source == *source).map(|input| input.when_back)
}

/// Whether `source` is live, for each time the session lists it.
async fn listed(bench: &Bench, source: &SourceRefOwned) -> Vec<bool> {
    let sources = bench.served.session().sources().list(&Bench::person()).await.expect("listed");
    sources.iter().filter(|listed| listed.source == *source).map(|listed| listed.live).collect()
}

/// Whether the session tells the device under `role` as one without sources.
async fn is_missing(bench: &Bench, role: &str) -> bool {
    let missing = bench.served.session().sources().missing(&Bench::person()).await.expect("told");
    missing.iter().any(|missing| missing.role.0.as_str() == role)
}

async fn waits(bench: &Bench, source: &SourceRefOwned) {
    until("the input waits for its device", async || stands(bench, source).await == Some(InputState::Waiting)).await;
}

async fn idle(bench: &Bench) -> bool {
    bench.served.capture().state(&Bench::person()).await.expect("readable") == CaptureState::Idle
}

/// Records take `number` of the card on a tape of its own, the first blocks let out and read.
async fn begun(bench: &Bench, input: &FakeInput, number: u32) -> TapeRun {
    let spec = RecordSpecOwned {
        sources: Some(sources(ROLE, &["samples"])),
        onto: RecordOntoOwned::Own { name: None },
    };
    let tape = record(bench, spec).await.expect("records");
    input.release(UMC202HD_ID, BLOCKS);
    holds_a_frame(bench, number).await;
    tape
}

/// Waits until take `number` of the card holds a frame.
async fn holds_a_frame(bench: &Bench, number: u32) {
    until("a frame of the take", async || {
        let inputs = bench.served.session().inputs().list(&Bench::person()).await.expect("listed");
        let card = inputs.iter().find(|input| input.source == samples());
        let take = card.and_then(|input| input.recording.as_ref());
        take.is_some_and(|take| take.number.get() == number && take.length.get() > 0)
    })
    .await;
}

/// The takes on the tape of `at`, in the order they joined it.
async fn takes(bench: &Bench, at: TapeRun) -> Vec<RunId> {
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    let runs = &tapes.iter().find(|listed| listed.tape == at.tape).expect("the recording's tape").runs;
    runs.iter().filter(|run| run.kind == RunKind::File).map(|run| run.run).collect()
}

/// The endpoint the take `run` was recorded from.
fn sound_card(bench: &Bench, run: RunId) -> Option<String> {
    let record = bench.commands.captures().store().run_record(run).expect("reads");
    sw_sound::card_of(&record).map(|card| card.id)
}

/// The tracks of the take `run` and their labels.
fn tracks(bench: &Bench, run: RunId) -> Vec<(TrackId, String)> {
    let described = bench.commands.captures().store().described(run).expect("described");
    let mut tracks: Vec<_> = described.tracks.values().map(|def| (track_def_id(def), def.label.clone())).collect();
    tracks.sort();
    tracks
}

#[tokio::test]
async fn a_card_that_is_back_is_recorded_on_the_same_tracks() {
    let bench = Bench::new();
    let input = card(&bench).await;
    let tape = begun(&bench, &input, 1).await;

    input.unplug(UMC202HD_ID).expect("the card is there");
    waits(&bench, &samples()).await;
    assert!(!idle(&bench).await, "the recording goes on without it");
    // what came before the card went is still told
    holds_a_frame(&bench, 1).await;
    assert_eq!(stands(&bench, &samples()).await, Some(InputState::Waiting));
    input.plug(UMC202HD_ID).expect("the card is there");
    until("the card records again", async || stands(&bench, &samples()).await == Some(InputState::Recording)).await;
    assert!(input.streaming(UMC202HD_ID));
    input.release(UMC202HD_ID, BLOCKS);
    holds_a_frame(&bench, 2).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");

    let takes = takes(&bench, tape).await;
    let [first, second] = takes[..] else {
        panic!("two takes on the one tape: {takes:?}")
    };
    assert_eq!(tracks(&bench, first), tracks(&bench, second), "on the same tracks");
    assert!(!input.streaming(UMC202HD_ID), "the stop ends the take that went on");
}

/// The id of the bench's second card, or of its one card on another port.
const OTHER_ID: &str = "fake:umc202hd-2";

/// The key of the endpoint [OTHER_ID].
fn other_key() -> String {
    format!("{SOUND_KEY_PREFIX}{OTHER_ID}")
}

/// Two endpoints of one product, as the system lists a card that was on two ports; the first under [ROLE].
async fn card_on_two_ports(bench: &Bench) -> Arc<FakeInput> {
    card_and(bench, FakeEndpoint::umc202hd()).await
}

/// The card under [ROLE] beside `other`, as the endpoint [OTHER_ID].
async fn card_and(bench: &Bench, other: FakeEndpoint) -> Arc<FakeInput> {
    let mut other = other.paced(FakePace::Stepped);
    other.endpoint.id = OTHER_ID.to_owned();
    let mut input = FakeInput::new(FakeEndpoint::umc202hd().paced(FakePace::Stepped));
    input.endpoints.push(other);
    let input = Arc::new(input);
    plugged(bench, Arc::clone(&input)).await;
    input
}

/// The card on another port is a new input: the person says that it is the missing one, and the recording goes on.
#[tokio::test]
async fn the_card_on_another_port_goes_on_once_the_person_binds_the_role_to_it() {
    let bench = Bench::new();
    let (hub, cx) = (bench.served.hub(), Bench::person());
    let input = card_on_two_ports(&bench).await;
    let label = MaxLen::new("Ice mic".to_owned()).expect("short");
    hub.label(&cx, key(&card_key()), Some(label)).await.expect("a found device");
    let tape = begun(&bench, &input, 1).await;
    input.unplug(UMC202HD_ID).expect("the card is there");
    waits(&bench, &samples()).await;
    // a try comes each second: this passes the first
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(!input.streaming(OTHER_ID), "another port is a new input");

    hub.bind(&cx, role(ROLE), key(&other_key())).await.expect("a card of the product");
    until("the card records again", async || stands(&bench, &samples()).await == Some(InputState::Recording)).await;
    assert!(input.streaming(OTHER_ID), "from the other port");
    input.release(OTHER_ID, BLOCKS);
    holds_a_frame(&bench, 2).await;
    bench.served.capture().stop(&cx, None).await.expect("stops");

    let takes = takes(&bench, tape).await;
    let [first, second] = takes[..] else {
        panic!("two takes on the one tape: {takes:?}")
    };
    assert_eq!(tracks(&bench, first), tracks(&bench, second), "on the same tracks");
    assert!(!is_split(&bench).await, "nothing to tell");
    assert_eq!(sound_card(&bench, second).as_deref(), Some(OTHER_ID), "the take tells the port it was on");
    let devices = hub.devices(&cx).await.expect("listed").into_inner();
    let other = devices.iter().find(|device| device.key == key(&other_key())).expect("found");
    assert_eq!(other.label.as_ref().map(|label| label.as_str()), Some("Ice mic"), "it has the name too");
    let kept = bench.commands.keeper().of(&other_key());
    assert_eq!(kept.name.as_deref(), Some("Ice mic"), "over a restart too");
}

#[tokio::test]
async fn a_device_of_another_product_does_not_take_the_place_of_a_card() {
    let bench = Bench::new();
    let input = card(&bench).await;
    begun(&bench, &input, 1).await;
    input.unplug(UMC202HD_ID).expect("the card is there");
    waits(&bench, &samples()).await;

    let other = bench.hub.plug("portwright", "B1", Arc::new(FakePortwright::new()));
    let bound = bench.served.hub().bind(&Bench::person(), role(ROLE), key(&other)).await;

    assert!(matches!(bound, Err(CallError::Api(HubError::WrongProduct))), "{bound:?}");
    assert_eq!(stands(&bench, &samples()).await, Some(InputState::Waiting), "it still waits for its card");
}

#[tokio::test]
async fn stop_waiting_ends_the_recording_and_the_next_one_waits_again() {
    let bench = Bench::new();
    let input = card(&bench).await;
    begun(&bench, &input, 1).await;
    input.unplug(UMC202HD_ID).expect("the card is there");
    waits(&bench, &samples()).await;

    let session = bench.served.session();
    session.inputs().when_back(&Bench::person(), samples(), WhenBack::Wait).await.expect("set");
    until("its one input stopped, the recording ended", async || idle(&bench).await).await;
    assert_ne!(stands(&bench, &samples()).await, Some(InputState::Waiting));
    input.plug(UMC202HD_ID).expect("the card is there");
    until("the card is listed again", async || when_back(&bench, &samples()).await.is_some()).await;
    assert_eq!(when_back(&bench, &samples()).await, Some(WhenBack::Wait), "kept until the next recording");

    begun(&bench, &input, 2).await;
    assert_eq!(when_back(&bench, &samples()).await, Some(WhenBack::Resume), "Stop waiting ended that wait only");
    input.unplug(UMC202HD_ID).expect("the card is there");
    waits(&bench, &samples()).await;
}

#[tokio::test]
async fn a_source_that_waits_stays_listed_while_its_device_is_away() {
    let bench = Bench::new();
    let input = card(&bench).await;
    begun(&bench, &input, 1).await;
    let inputs = bench.served.session().inputs().list(&Bench::person()).await.expect("listed");
    let format = inputs.iter().find(|input| input.source == samples()).expect("an input").format;
    assert!(format.is_some(), "it records at one");
    input.unplug(UMC202HD_ID).expect("the card is there");
    waits(&bench, &samples()).await;

    assert_eq!(listed(&bench, &samples()).await, [false], "once, and not live");
    assert!(!is_missing(&bench, ROLE).await, "it is listed");
    let inputs = bench.served.session().inputs().list(&Bench::person()).await.expect("listed");
    let away = inputs.iter().find(|input| input.source == samples()).expect("an input");
    assert_eq!(away.format, format, "the rate and bits of its recording stay told");
    input.plug(UMC202HD_ID).expect("the card is there");
    until("it is live again", async || listed(&bench, &samples()).await == [true]).await;
}

#[tokio::test(start_paused = true)]
async fn a_stream_that_waits_stays_listed_while_its_device_is_away() {
    let bench = Bench::new();
    stream_away(&bench).await;
    waits(&bench, &received()).await;

    assert_eq!(listed(&bench, &received()).await, [false], "once, and not live");
    assert!(!is_missing(&bench, "pw0").await, "it is listed");
}

/// A card that delivers other channels than the missing one goes on with new tracks, and the input tells so.
#[tokio::test]
async fn a_card_of_another_format_goes_on_with_tracks_of_its_own() {
    let bench = Bench::new();
    let (hub, cx) = (bench.served.hub(), Bench::person());
    let mut one_channel = FakeEndpoint::umc202hd();
    one_channel.formats = vec![Format::int(48_000, 1, Container::bounded(32), 24)];
    let input = card_and(&bench, one_channel).await;
    let tape = begun(&bench, &input, 1).await;
    input.unplug(UMC202HD_ID).expect("the card is there");
    waits(&bench, &samples()).await;

    hub.bind(&cx, role(ROLE), key(&other_key())).await.expect("a card of the product");
    until("the other card records", async || input.streaming(OTHER_ID)).await;
    input.release(OTHER_ID, BLOCKS);
    holds_a_frame(&bench, 2).await;
    assert!(is_split(&bench).await, "told while it runs");
    bench.served.capture().stop(&cx, None).await.expect("stops");

    let takes = takes(&bench, tape).await;
    let [first, second] = takes[..] else {
        panic!("two takes on the one tape: {takes:?}")
    };
    let (first, second) = (tracks(&bench, first), tracks(&bench, second));
    assert!(
        first.iter().all(|(track, _)| second.iter().all(|(other, _)| track != other)),
        "{first:?} {second:?}"
    );
    assert!(is_split(&bench).await, "and once it ended");
}

/// Whether the card's recording tells that it went on with new tracks.
async fn is_split(bench: &Bench) -> bool {
    let inputs = bench.served.session().inputs().list(&Bench::person()).await.expect("listed");
    let card = inputs.iter().find(|input| input.source == samples()).expect("listed");
    card.recording.as_ref().expect("it recorded").is_split
}

/// Two alike that are there at once are two cards: the role moved to the other one records on tracks of its own.
#[tokio::test]
async fn two_cards_of_one_product_share_no_tracks() {
    let bench = Bench::new();
    let (hub, cx) = (bench.served.hub(), Bench::person());
    let input = card_on_two_ports(&bench).await;
    let one = begun(&bench, &input, 1).await;
    bench.served.capture().stop(&cx, None).await.expect("stops");
    hub.bind(&cx, role(ROLE), key(&other_key())).await.expect("found");
    hub.connect(&cx, role(ROLE)).await.expect("bound");
    let spec = RecordSpecOwned {
        sources: Some(sources(ROLE, &["samples"])),
        onto: RecordOntoOwned::Own { name: None },
    };
    let other = record(&bench, spec).await.expect("records");
    input.release(OTHER_ID, BLOCKS);
    holds_a_frame(&bench, 2).await;
    bench.served.capture().stop(&cx, None).await.expect("stops");

    let (first, second) = (takes(&bench, one).await[0], takes(&bench, other).await[0]);
    let (first, second) = (tracks(&bench, first), tracks(&bench, second));
    assert!(
        first.iter().all(|(track, _)| second.iter().all(|(other, _)| track != other)),
        "{first:?} {second:?}"
    );
}

#[tokio::test]
async fn a_card_set_to_wait_for_a_click_ends_its_recording_as_it_goes() {
    let bench = Bench::new();
    let input = card(&bench).await;
    let tape = begun(&bench, &input, 1).await;
    let session = bench.served.session();
    session.inputs().when_back(&Bench::person(), samples(), WhenBack::Wait).await.expect("set");
    assert!(!idle(&bench).await, "it records while its card is there");

    input.unplug(UMC202HD_ID).expect("the card is there");

    until("the recording ended", async || idle(&bench).await).await;
    assert_eq!(takes(&bench, tape).await.len(), 1, "what came before is kept");
}

#[tokio::test]
async fn a_stop_of_everything_ends_the_wait() {
    let bench = Bench::new();
    let input = card(&bench).await;
    begun(&bench, &input, 1).await;
    input.unplug(UMC202HD_ID).expect("the card is there");
    waits(&bench, &samples()).await;

    bench.served.capture().stop(&Bench::person(), None).await.expect("it still records");

    assert!(idle(&bench).await);
    until("nothing waits", async || stands(&bench, &samples()).await != Some(InputState::Waiting)).await;
}

#[tokio::test]
async fn a_project_that_closes_ends_the_wait() {
    let bench = Bench::on_files();
    let input = card(&bench).await;
    begun(&bench, &input, 1).await;
    input.unplug(UMC202HD_ID).expect("the card is there");
    waits(&bench, &samples()).await;

    let session = bench.served.session();
    session.project().discard_and_close(&Bench::person()).await.expect("closed");

    until("nothing waits", async || stands(&bench, &samples()).await != Some(InputState::Waiting)).await;
}

/// A card whose stream breaks off with a refusal once `broken`, though the card stays.
struct Breaking {
    input: FakeInput,
    broken: Arc<AtomicBool>,
}

struct BreakingStream {
    stream: FakeStream,
    broken: Arc<AtomicBool>,
}

impl AudioInput for Breaking {
    type Stream = BreakingStream;

    fn backend(&self) -> &'static str {
        self.input.backend()
    }

    fn endpoints(&self) -> Result<Vec<EndpointOwned>, RefusalOwned> {
        self.input.endpoints()
    }

    fn probe(&self, id: &str) -> Result<ProbeOwned, RefusalOwned> {
        self.input.probe(id)
    }

    fn state(&self, id: &str) -> Result<StateOwned, RefusalOwned> {
        self.input.state(id)
    }

    fn open(&self, id: &str, format: Format, period: Period) -> Result<BreakingStream, RefusalOwned> {
        let stream = self.input.open(id, format, period)?;
        Ok(BreakingStream { stream, broken: Arc::clone(&self.broken) })
    }
}

impl CaptureStream for BreakingStream {
    fn info(&self) -> &StreamInfoOwned {
        self.stream.info()
    }

    fn start(&mut self) -> Result<(), RefusalOwned> {
        self.stream.start()
    }

    fn stop(&mut self) -> Result<(), RefusalOwned> {
        self.stream.stop()
    }

    fn next(&mut self, wait: Duration) -> Result<Option<Captured<'_>>, RefusalOwned> {
        if self.broken.load(Ordering::Relaxed) {
            return Err(RefusalOwned::InUse);
        }
        self.stream.next(wait)
    }
}

/// A take that ended by itself while its card stayed records nothing more, so its source is not told as recorded.
#[tokio::test]
async fn a_take_that_fails_ends_its_recording() {
    let bench = Bench::new();
    let broken = Arc::new(AtomicBool::new(false));
    let input = FakeInput::new(FakeEndpoint::umc202hd().paced(FakePace::Stepped));
    let input = Arc::new(Breaking { input, broken: Arc::clone(&broken) });
    plugged(&bench, Arc::clone(&input)).await;
    begun(&bench, &input.input, 1).await;

    broken.store(true, Ordering::Relaxed);

    until("the recording ended", async || idle(&bench).await).await;
    assert_ne!(stands(&bench, &samples()).await, Some(InputState::Recording));
}

#[tokio::test]
async fn the_tracks_of_a_card_have_the_persons_name_of_it() {
    let bench = Bench::new();
    let input = card(&bench).await;
    let label = MaxLen::new("Desk microphone".to_owned()).expect("short");
    bench
        .served
        .hub()
        .label(&Bench::person(), key(&card_key()), Some(label))
        .await
        .expect("a found device");

    let tape = begun(&bench, &input, 1).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");

    let takes = takes(&bench, tape).await;
    let labels = tracks(&bench, takes[0]);
    assert!(labels.iter().all(|(_, label)| label.starts_with("Desk microphone")), "{labels:?}");
}

/// The console's items as a source.
fn received() -> SourceRefOwned {
    sources("pw0", &["console[0].received"]).remove(0)
}

/// A recording of the console of `pw0`, its device gone after one item.
async fn stream_away(bench: &Bench) -> TapeRun {
    let tape = record(bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(bench, tape, 1).await;
    bench.commands.unmount("pw0");
    tape
}

#[tokio::test(start_paused = true)]
async fn stop_waiting_ends_the_recording_of_a_stream() {
    let bench = Bench::new();
    let tape = stream_away(&bench).await;
    waits(&bench, &received()).await;

    let session = bench.served.session();
    session.inputs().when_back(&Bench::person(), received(), WhenBack::Wait).await.expect("set");
    until("its one source stopped, the recording ended", async || idle(&bench).await).await;
    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");

    let items: usize = recorded(&bench, tape, 0).await.iter().map(Vec::len).sum();
    assert_eq!(items, 1, "nothing is recorded after it");
}

#[tokio::test(start_paused = true)]
async fn a_stream_waits_only_until_its_device_is_back() {
    let bench = Bench::new();
    let tape = stream_away(&bench).await;
    waits(&bench, &received()).await;

    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");
    recorded(&bench, tape, 2).await;

    assert_ne!(stands(&bench, &received()).await, Some(InputState::Waiting));
}

/// The same device on another USB port keeps its key: only its place tells that it moved.
#[tokio::test(start_paused = true)]
async fn a_stream_on_another_port_goes_on_once_the_person_binds_the_role_to_its_device() {
    let bench = Bench::new();
    let (hub, cx) = (bench.served.hub(), Bench::person());
    let (a, device) = plug(&bench, "A");
    hub.connect(&cx, role("portwright0")).await.expect("A has it");
    let console = sources("portwright0", &["console[0].received"]);
    let source = console[0].clone();
    let spec = RecordSpecOwned { sources: Some(console), onto: RecordOntoOwned::Gathering };
    let tape = record(&bench, spec).await.expect("a tape");
    device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    bench.hub.unplug(&a);
    waits(&bench, &source).await;

    let (a, device) = plug(&bench, "A");
    bench.hub.move_to_port(&a, "usb 3-2");
    hub.connect(&cx, role("portwright0")).await.expect("A has it");
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert_eq!(stands(&bench, &source).await, Some(InputState::Waiting), "another port is a new input");

    hub.bind(&cx, role("portwright0"), key(&a)).await.expect("found");
    until("it records again", async || stands(&bench, &source).await == Some(InputState::Recording)).await;
    device.consoles()[0].receive("again");
    recorded(&bench, tape, 2).await;
}
