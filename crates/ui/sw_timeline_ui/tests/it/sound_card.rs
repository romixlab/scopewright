//! A sound card's take draws where it stands on the session's time while it records (TL-279): follow, at the session's
//! now, shows its newest sample. A second take in one session draws beside the first (TL-281).

use crate::record::Bench;
use crate::spectrogram::{choose, open_menu, pick_stop};
use crate::{harness, harness_stepped, settle};
use eventfull_audio_in::{
    AudioInput, CaptureStream, Captured, Container, EndpointOwned, FakeEndpoint, FakeInput, FakeStream, Format, Period, ProbeOwned,
    RefusalOwned, StateOwned, StreamInfoOwned, UMC202HD_ID,
};
use eventfull_view::status::LaneState;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, AnalysesByKind, SpectrogramInfo, SpectrogramSettings};
use sw_api::sw_session_api::{JobInfoOwned, JobStateOwned, Jobs as _, Session as _};
use sw_api_types::{DeviceKeyOwned, RoleOwned, RunId, SessionTime, SourceRefOwned, TimeRange, TrackId, TrackRef};
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_devices::{FakeHub, SOUND_KEY_PREFIX, SoundPort};
use sw_devices_api::Hub as _;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use wire_weaver::ww_api::mount::MountNameOwned;
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::Nanos;

const S: i64 = 1_000_000_000;
/// A block of the fake card.
const BLOCK_NS: i64 = S / 100;
/// How many blocks the card delivers: 3 s of sound.
const BLOCKS: i64 = 300;
/// How many blocks each of two takes holds, 1.4 s: past its first sealed samples, so the lane draws them all.
const TAKE_BLOCKS: i64 = 140;
/// A window with room for the card's lanes and an analysis's under them.
const TALL: [f32; 2] = [900.0, 640.0];
/// The role the card is bound to.
const ROLE: &str = "mic0";
/// Item id of the format in `AudioInputApi`.
const FORMAT: u32 = 4;
const AT_96K: Format = Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3);
/// The format of a card of three channels.
const THREE_CHANNELS: Format = Format::int(96_000, 3, Container::bounded(32), 24).with_mask(0x7);
/// How long the card's thread may take to write a block before the test gives up.
const WRITTEN_WITHIN: Duration = Duration::from_secs(30);
/// Frames a new lane may take to show, 100 ms at 60 frames a second.
const LANE_WITHIN_FRAMES: usize = 6;

/// The test's end of a [SlowCard]'s stream.
pub(crate) struct Blocks {
    due: Sender<()>,
    written: Receiver<()>,
}

impl Blocks {
    /// Lets the card deliver its next block, and returns once the take wrote it.
    pub(crate) fn deliver(&self) {
        self.due.send(()).expect("the card records");
        self.written.recv_timeout(WRITTEN_WITHIN).expect("the block is written");
    }
}

/// The card's end of [Blocks].
type Gate = (Receiver<()>, Sender<()>);

/// The fake card, its streams each delivering a block only when the test lets it.
struct SlowCard {
    card: FakeInput,
    /// The gates of the streams still to open, the last first.
    gates: Mutex<Vec<Gate>>,
}

impl SlowCard {
    /// The card, which takes `format` too, and the blocks of each of its `TAKES` streams, in the order they open.
    fn new<const TAKES: usize>(format: Format) -> (Self, [Blocks; TAKES]) {
        let mut gates = Vec::new();
        let blocks = std::array::from_fn(|_| {
            let ((due, wait), (told, written)) = (channel(), channel());
            gates.push((wait, told));
            Blocks { due, written }
        });
        gates.reverse();
        let mut endpoint = FakeEndpoint::umc202hd();
        if !endpoint.formats.contains(&format) {
            endpoint.formats.push(format);
        }
        let card = FakeInput::new(endpoint);
        (Self { card, gates: Mutex::new(gates) }, blocks)
    }
}

impl AudioInput for SlowCard {
    type Stream = SlowStream;

    fn backend(&self) -> &'static str {
        self.card.backend()
    }

    fn endpoints(&self) -> Result<Vec<EndpointOwned>, RefusalOwned> {
        self.card.endpoints()
    }

    fn probe(&self, id: &str) -> Result<ProbeOwned, RefusalOwned> {
        self.card.probe(id)
    }

    fn state(&self, id: &str) -> Result<StateOwned, RefusalOwned> {
        self.card.state(id)
    }

    fn open(&self, id: &str, format: Format, period: Period) -> Result<SlowStream, RefusalOwned> {
        let stream = self.card.open(id, format, period)?;
        let (due, written) = self.gates.lock().expect("not poisoned").pop().expect("a take the test asked for");
        Ok(SlowStream { stream, due, written, step: Step::Waits })
    }
}

/// What a [SlowStream] does next.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Waits for the test to let a block go.
    Waits,
    /// Delivers up to the next block.
    Delivers,
    /// Tells the test that the block delivered is written.
    Tells,
    /// Delivers what is left after a stop.
    Ends,
}

struct SlowStream {
    stream: FakeStream,
    due: Receiver<()>,
    written: Sender<()>,
    step: Step,
}

impl CaptureStream for SlowStream {
    fn info(&self) -> &StreamInfoOwned {
        self.stream.info()
    }

    fn start(&mut self) -> Result<(), RefusalOwned> {
        self.stream.start()
    }

    fn stop(&mut self) -> Result<(), RefusalOwned> {
        self.step = Step::Ends;
        self.stream.stop()
    }

    fn next(&mut self, wait: Duration) -> Result<Option<Captured<'_>>, RefusalOwned> {
        if self.step == Step::Tells {
            self.written.send(()).expect("the test listens");
            self.step = Step::Waits;
        }
        if self.step == Step::Waits {
            match self.due.recv_timeout(wait) {
                Ok(()) => self.step = Step::Delivers,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return Ok(None),
            }
        }
        let next = self.stream.next(wait)?;
        if self.step == Step::Delivers && matches!(next, Some(Captured::Block(_))) {
            self.step = Step::Tells;
        }
        Ok(next)
    }
}

fn role() -> RoleOwned {
    RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"))
}

/// Binds the card to [ROLE] and mounts it, its format [AT_96K], for `TAKES` takes.
pub(crate) fn plug_card<const TAKES: usize>(bench: &Bench) -> [Blocks; TAKES] {
    plug_card_at(bench, AT_96K)
}

/// [plug_card] with the card set to `format`.
fn plug_card_at<const TAKES: usize>(bench: &Bench, format: Format) -> [Blocks; TAKES] {
    let (card, blocks) = SlowCard::new(format);
    bench.commands.use_hub(Arc::new(SoundPort::new(Arc::new(FakeHub::new()), Arc::new(card))));
    let served = bench.commands.clone().served();
    let cx = CallContext::local();
    let key = DeviceKeyOwned(MaxLen::new(format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")).expect("short"));
    bench.run(async {
        served.hub().bind(&cx, role(), key).await.expect("the card is found");
        served.hub().connect(&cx, role()).await.expect("bound");
        let name = MountNameOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
        let index = served.devices_index_of(&cx, name).await.expect("readable").expect("mounted");
        let format = Some(format).to_ww_bytes_owned().expect("encodes");
        let slot = served.devices(&cx, index).await.expect("mounted");
        slot.api(&cx).await.expect("readable").expect("the card has a model");
        let written = slot.write(&cx, &[FORMAT], format).await.expect("the format is asked");
        assert_eq!(written, wire_weaver::by_path::Written::Done);
    });
    blocks
}

/// Records the card's samples from now on.
pub(crate) fn record_card(bench: &Bench) {
    let source = SourceRefOwned {
        role: role(),
        path: MaxLen::new("samples".to_owned()).expect("short"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one source")),
        onto: RecordOntoOwned::Own { name: None },
    };
    let served = bench.commands.clone().served();
    bench.run(async { served.capture().record(&CallContext::local(), spec).await }).expect("records");
}

pub(crate) fn stop(bench: &Bench) {
    let served = bench.commands.clone().served();
    bench.run(async { served.capture().stop(&CallContext::local(), None).await }).expect("stops");
}

/// The card's run, while it records.
pub(crate) fn take(bench: &Bench) -> RunId {
    let snapshot = bench.commands.captures().store().snapshot().expect("the store is readable");
    let mut takes = snapshot.runs.iter().filter(|(_, held)| !held.series.is_empty());
    *takes.next().expect("the card's samples").0
}

/// The session time the newest block of `run` ends at.
fn newest(bench: &Bench, run: RunId) -> i64 {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let held = snapshot.runs.get(&run).expect("the take is written");
    let items = held.tracks.values().flat_map(|track| track.items(None, store.cache()).expect("reads").items);
    let end = items.map(|item| item.end).max().expect("a block is written");
    let place = captures.place_of(run).expect("the run is described");
    end + place.expect("the card's clock stands on the session's").at.zero().0
}

/// The session is open for 83 s before the card records, and its first block comes 2 s later: follow's now is the end
/// of the newest sample, in the window, and Stop leaves the take where it stood.
#[test]
fn follow_shows_the_newest_sample_of_a_card_that_starts_late() {
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    bench.clock.now_ns.store(83 * S, Ordering::SeqCst);
    let [blocks] = plug_card(&bench);
    record_card(&bench);
    settle(&mut h);
    for block in 0..BLOCKS {
        let now = 85 * S + block * BLOCK_NS;
        bench.clock.now_ns.store(now, Ordering::SeqCst);
        blocks.deliver();
        if block == 0 {
            settle(&mut h);
        }
    }
    settle(&mut h);
    let (now, run) = (85 * S + (BLOCKS - 1) * BLOCK_NS, take(&bench));
    assert_eq!(newest(&bench, run), now, "the newest sample is at the session's now");
    let panel = &h.state().panel;
    assert_eq!(panel.error(), None);
    assert!(panel.follows(), "the recording turns follow on");
    let window = panel.window().expect("the view is drawn");
    let (start, at) = (window.start().get(), now as f64 / S as f64);
    assert!(
        (start..=start + window.span().get()).contains(&at),
        "the newest sample is in the window: {window:?}"
    );
    h.snapshot_options("sound_card_recording", &sw_ui_testkit::snapshot_options());

    let stood = bench.commands.captures().place_of(run).expect("described");
    bench.clock.now_ns.store(90 * S, Ordering::SeqCst);
    stop(&bench);
    let stands = bench.commands.captures().place_of(run).expect("described");
    assert_eq!(stands, stood, "Stop leaves the take where it stood");
}

/// Takes of [TAKE_BLOCKS] each, from 1 s and from 4 s on: while the second records, both draw on the card's lane.
#[test]
fn a_second_take_draws_beside_the_first_while_it_records() {
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    let takes: [Blocks; 2] = plug_card(&bench);
    for (from, blocks) in [1, 4].into_iter().zip(&takes) {
        if from > 1 {
            stop(&bench);
        }
        bench.clock.now_ns.store(from * S, Ordering::SeqCst);
        record_card(&bench);
        for block in 1..=TAKE_BLOCKS {
            bench.clock.now_ns.store(from * S + block * BLOCK_NS, Ordering::SeqCst);
            blocks.deliver();
        }
        settle(&mut h);
    }
    assert_eq!(h.state().panel.error(), None);
    h.snapshot_options("sound_card_second_take", &sw_ui_testkit::snapshot_options());
}

/// How many samples a channel of the card's `run` holds sealed: what an analysis can read; its track.
fn sealed(bench: &Bench, run: RunId) -> (TrackId, u64) {
    let snapshot = bench.commands.captures().store().snapshot().expect("the store is readable");
    let held = snapshot.runs.get(&run).expect("the take is written");
    let (track, series) = held.series.iter().next().expect("the card's samples");
    (*track, series.samples().start)
}

/// Lets the session's work go on until its one spectrogram holds every time step of the first `samples` of its input
/// and, once the input `ended`, its job is done; the spectrogram and its job.
pub(crate) fn reaches(bench: &Bench, samples: u64, ended: bool) -> (SpectrogramInfo, JobInfoOwned) {
    let served = bench.commands.clone().served();
    let cx = CallContext::local();
    let session = served.session();
    let started = std::time::Instant::now();
    loop {
        let (one, job) = bench.run(async {
            tokio::task::yield_now().await;
            let listed = AnalysesByKind::of(session.analyses().list(&cx).await.expect("listed").into_inner());
            let one = *listed.spectrograms.first().expect("one spectrogram");
            let job = session.jobs().one(&cx, one.job.expect("of this session")).await.expect("listed");
            (one, job)
        });
        let (fft, overlap) = (u64::from(one.settings.fft.get()), u64::from(one.settings.overlap.get()));
        let steps = samples.checked_sub(fft).map_or(0, |past| past / (fft - overlap) + 1);
        let running = job.state == JobStateOwned::Running;
        if one.steps.get() >= steps && running != ended {
            assert_eq!(one.steps.get(), steps, "every time step of {samples} samples, no more");
            return (one, job);
        }
        assert!(running, "{} of {steps} time steps, then {:?}", one.steps.get(), job.state);
        assert!(started.elapsed() < WRITTEN_WITHIN, "{} of {steps} time steps: {job:?}", one.steps.get());
    }
}

/// A spectrogram begun while the card records holds every time step of the samples the card delivered, sealed or
/// not, after a change of its FFT size too, and is whole once the take ends (TL-300, TL-315).
#[test]
fn a_spectrogram_follows_a_card_until_its_take_ends() {
    let bench = Bench::new();
    let mut h = harness_stepped(bench.commands.clone(), TimelinePanel::default(), (TALL, 1.0 / 60.0));
    settle(&mut h);
    let [blocks] = plug_card(&bench);
    bench.clock.now_ns.store(S, Ordering::SeqCst);
    record_card(&bench);
    let mut delivered = 0;
    // the samples delivered so far
    let mut deliver = |count: i64| {
        for _ in 0..count {
            delivered += 1;
            bench.clock.now_ns.store(S + delivered * BLOCK_NS, Ordering::SeqCst);
            blocks.deliver();
        }
        u64::from(AT_96K.rate.get()) * u64::try_from(delivered * BLOCK_NS).expect("positive") / S.unsigned_abs()
    };
    let first = deliver(TAKE_BLOCKS);
    settle(&mut h);
    let (sound, held) = sealed(&bench, take(&bench));
    assert!(held < first, "the last samples are not sealed yet");
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    reaches(&bench, first, false);
    settle(&mut h);

    let second = deliver(TAKE_BLOCKS);
    let (one, _) = reaches(&bench, second, false);
    settle(&mut h);
    assert!(h.state().panel.lane_rect(one.output.track).is_some(), "its lane draws while the card records");
    h.snapshot_options("sound_card_spectrogram_live", &sw_ui_testkit::snapshot_options());

    open_menu(&mut h, one.output.track);
    pick_stop(&mut h, "FFT size", "1024 ");
    let (again, _) = reaches(&bench, second, false);
    assert_eq!(again.settings.fft.get(), 1024, "computed again");
    let third = deliver(TAKE_BLOCKS);
    reaches(&bench, third, false);
    // a block at a time
    let mut last = third;
    for _ in 0..10 {
        last = deliver(1);
        reaches(&bench, last, false);
    }

    stop(&bench);
    let (_, job) = reaches(&bench, last, true);
    assert_eq!(job.state, JobStateOwned::Done);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    h.snapshot_options("sound_card_spectrogram_ended", &sw_ui_testkit::snapshot_options());
}

/// A spectrogram begun on a card of three channels before a sample is sealed or an FFT frame is full has its lane in
/// the next frames, its light computing, and its first time step once the first frame's samples came (TL-315).
#[test]
fn a_spectrograms_lane_is_there_before_its_first_frame() {
    let bench = Bench::new();
    let mut h = harness_stepped(bench.commands.clone(), TimelinePanel::default(), (TALL, 1.0 / 60.0));
    settle(&mut h);
    let [blocks] = plug_card_at(&bench, THREE_CHANNELS);
    bench.clock.now_ns.store(S, Ordering::SeqCst);
    record_card(&bench);
    let deliver = |block: i64| {
        bench.clock.now_ns.store(S + block * BLOCK_NS, Ordering::SeqCst);
        blocks.deliver();
    };
    deliver(1);
    settle(&mut h);
    let (sound, held) = sealed(&bench, take(&bench));
    assert_eq!(held, 0, "nothing is sealed");
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    // the 960 samples of a block are less than the FFT's 4096
    let (one, _) = reaches(&bench, 960, false);
    h.run_steps(LANE_WITHIN_FRAMES);
    let panel = &h.state().panel;
    assert!(panel.lane_rect(one.output.track).is_some(), "its lane is there");
    let state = panel.lane_state(one.output.track);
    assert!(matches!(state, Some(LaneState::Computing { .. })), "{state:?}");
    for block in 2..=5 {
        deliver(block);
    }
    let (one, _) = reaches(&bench, 5 * 960, false);
    assert_eq!(one.steps.get(), 1, "the first frame");
    stop(&bench);
}

/// An analysis over a span of a take ends once the card holds the span, not with the take (TL-300).
#[test]
fn a_spans_spectrogram_ends_while_the_card_records() {
    let bench = Bench::new();
    let [blocks] = plug_card(&bench);
    bench.clock.now_ns.store(S, Ordering::SeqCst);
    record_card(&bench);
    let deliver = |blocks_done: core::ops::Range<i64>| {
        for block in blocks_done {
            bench.clock.now_ns.store(S + (block + 1) * BLOCK_NS, Ordering::SeqCst);
            blocks.deliver();
        }
    };
    deliver(0..TAKE_BLOCKS);
    let run = take(&bench);
    let (track, first) = sealed(&bench, run);
    // from inside what is sealed to past it
    let shift = bench.commands.captures().place_of(run).expect("readable").expect("placed").at.zero().0;
    let at = |ns: i64| SessionTime::new(Nanos::new(shift + ns));
    let span = TimeRange::new(at(S), at(2 * S)).expect("a range");
    assert!(first < 2 * u64::from(AT_96K.rate.get()), "the span is not whole yet");
    let served = bench.commands.clone().served();
    let session = served.session();
    let job = bench.run(async {
        let input = TrackRef { run, track };
        let settings = SpectrogramSettings::DEFAULT;
        session.analyses().start_span(&CallContext::local(), input, span, settings.into()).await
    });
    let job = job.expect("begun over the span");
    let state = || bench.run(async { session.jobs().one(&CallContext::local(), job).await.expect("listed") });
    let until = |wanted: &dyn Fn(&JobInfoOwned) -> bool| {
        let started = std::time::Instant::now();
        loop {
            bench.run(tokio::task::yield_now());
            let now = state();
            if wanted(&now) {
                return now;
            }
            assert!(started.elapsed() < WRITTEN_WITHIN, "{now:?}");
        }
    };
    let waits = until(&|job| job.phase.as_str() == "following live" || job.state != JobStateOwned::Running);
    assert_eq!(waits.state, JobStateOwned::Running, "the span is not whole: {waits:?}");
    deliver(TAKE_BLOCKS..2 * TAKE_BLOCKS);
    let ended = until(&|job| job.state != JobStateOwned::Running);
    assert_eq!(ended.state, JobStateOwned::Done);
    assert!(bench.commands.captures().store().is_written(run), "the card still records");
    stop(&bench);
}
