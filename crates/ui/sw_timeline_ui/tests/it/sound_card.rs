//! A sound card's take draws where it stands on the session's time while it records (TL-279): follow, at the session's
//! now, shows its newest sample. A second take in one session draws beside the first (TL-281).

use crate::record::Bench;
use crate::{harness, settle};
use eventfull_audio_in::{
    AudioInput, CaptureStream, Captured, Container, EndpointOwned, FakeEndpoint, FakeInput, FakeStream, Format, Period, ProbeOwned,
    RefusalOwned, StateOwned, StreamInfoOwned, UMC202HD_ID,
};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{DeviceKeyOwned, RoleOwned, RunId, SourceRefOwned};
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_devices::{FakeHub, SOUND_KEY_PREFIX, SoundPort};
use sw_devices_api::Hub as _;
use wire_weaver::CallContext;
use wire_weaver::ww_api::mount::MountNameOwned;
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};

const S: i64 = 1_000_000_000;
/// A block of the fake card.
const BLOCK_NS: i64 = S / 100;
/// How many blocks the card delivers: 3 s of sound.
const BLOCKS: i64 = 300;
/// How many blocks each of two takes holds, 1.4 s: past its first sealed samples, so the lane draws them all.
const TAKE_BLOCKS: i64 = 140;
/// The role the card is bound to.
const ROLE: &str = "mic0";
/// Item id of the format in `AudioInputApi`.
const FORMAT: u32 = 4;
const AT_96K: Format = Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3);
/// How long the card's thread may take to write a block before the test gives up.
const WRITTEN_WITHIN: Duration = Duration::from_secs(30);

/// The test's end of a [SlowCard]'s stream.
struct Blocks {
    due: Sender<()>,
    written: Receiver<()>,
}

impl Blocks {
    /// Lets the card deliver its next block, and returns once the take wrote it.
    fn deliver(&self) {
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
    /// The card and the blocks of each of its `TAKES` streams, in the order they open.
    fn new<const TAKES: usize>() -> (Self, [Blocks; TAKES]) {
        let mut gates = Vec::new();
        let blocks = std::array::from_fn(|_| {
            let ((due, wait), (told, written)) = (channel(), channel());
            gates.push((wait, told));
            Blocks { due, written }
        });
        gates.reverse();
        let card = FakeInput::new(FakeEndpoint::umc202hd());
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

/// Binds the card to [ROLE] and mounts it, its format set, for `TAKES` takes.
fn plug_card<const TAKES: usize>(bench: &Bench) -> [Blocks; TAKES] {
    let (card, blocks) = SlowCard::new();
    bench.commands.use_hub(Arc::new(SoundPort::new(Arc::new(FakeHub::new()), Arc::new(card))));
    let served = bench.commands.clone().served();
    let cx = CallContext::local();
    let key = DeviceKeyOwned(MaxLen::new(format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")).expect("short"));
    bench.run(async {
        served.hub().bind(&cx, role(), key).await.expect("the card is found");
        served.hub().connect(&cx, role()).await.expect("bound");
        let name = MountNameOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
        let index = served.devices_index_of(&cx, name).await.expect("readable").expect("mounted");
        let format = Some(AT_96K).to_ww_bytes_owned().expect("encodes");
        let slot = served.devices(&cx, index).await.expect("mounted");
        slot.write(&cx, &[FORMAT], format).await.expect("the format is set");
    });
    blocks
}

/// Records the card's samples from now on.
fn record_card(bench: &Bench) {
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

fn stop(bench: &Bench) {
    let served = bench.commands.clone().served();
    bench.run(async { served.capture().stop(&CallContext::local(), None).await }).expect("stops");
}

/// The card's run, while it records.
fn take(bench: &Bench) -> RunId {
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
    end + place.expect("the card's clock stands on the session's").shift.0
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
