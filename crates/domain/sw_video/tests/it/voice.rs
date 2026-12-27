//! The voice of a film from sound cards in memory, through the port of the real ones: what is opened and when, and
//! which sample of the card is heard at which moment of the film.

use eventfull_audio_in::{
    AudioInput as _, Block, CaptureStream, Captured, Container, FakeEndpoint, FakeInput, FakePace, FakeStep, Format, Mode, Periods,
    RefusalOwned, SessionState, StreamInfoOwned, UMC202HD_ID, fake_samples,
};
use futures_lite::future::block_on;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use sw_api_types::{RoleOwned, SessionSpan, SessionTime, SourceRefOwned, cut_text};
use sw_devices::{
    HubPort, NoDevices, SOUND_KEY_PREFIX, SoundError, SoundOpened, SoundPort, SoundStream, VoiceCard, VoiceOpened, VoiceSource,
};
use sw_picture_api::video::ClipSpan;
use sw_video::{Voice, VoiceLost};
use ww_si::{Millis, Nanos};

/// Longest a test waits for the reader's thread: far past any load.
const WAIT_MAX: Duration = Duration::from_secs(60);
/// Samples of a side in a second of the film.
const RATE: usize = 48_000;
/// The host time a stream in memory starts at.
const STARTED: f64 = 1_000_000.0;

/// What the voice's thread did with its stream.
#[derive(Default)]
struct Told {
    /// Blocks taken, and streams closed.
    done: Mutex<(u64, u64)>,
    changed: Condvar,
}

impl Told {
    fn tell(&self, change: impl FnOnce(&mut (u64, u64))) {
        change(&mut self.done.lock().expect("no test panics with it"));
        self.changed.notify_all();
    }

    /// Waits until `is_done` of the blocks taken and the streams closed.
    fn wait(&self, what: &str, is_done: impl Fn((u64, u64)) -> bool) {
        let done = self.done.lock().expect("no test panics with it");
        let waited = self.changed.wait_timeout_while(done, WAIT_MAX, |done| !is_done(*done));
        let (done, late) = waited.expect("no test panics with it");
        assert!(!late.timed_out(), "{what}: not within {WAIT_MAX:?}, at {done:?}");
    }
}

/// Tells that a stream is closed, dropped after it.
struct Closing(Arc<Told>);

impl Drop for Closing {
    fn drop(&mut self) {
        self.0.tell(|done| done.1 += 1);
    }
}

/// A stream whose card runs `ppm` faster than the PC, and which tells when a block was taken.
struct Watched {
    stream: SoundStream,
    ppm: f64,
    is_given: bool,
    closing: Closing,
}

impl CaptureStream for Watched {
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
        if core::mem::take(&mut self.is_given) {
            self.closing.0.tell(|done| done.0 += 1);
        }
        let (skew, started) = (1.0 + self.ppm / 1e6, STARTED);
        let skewed = |host: Nanos<u64>| Nanos::new((started + (host.get() as f64 - started) / skew).round() as u64);
        let Some(captured) = self.stream.next(wait)? else { return Ok(None) };
        Ok(Some(match captured {
            Captured::Block(block) => {
                self.is_given = true;
                Captured::Block(Block {
                    host_time: skewed(block.host_time),
                    read_time: skewed(block.read_time),
                    ..block
                })
            }
            event @ Captured::Event(_) => event,
        }))
    }
}

/// One sound card behind the port, its blocks let out by the test.
struct Bench {
    input: Arc<FakeInput>,
    port: SoundPort<FakeInput>,
    told: Arc<Told>,
    ppm: f64,
}

impl Bench {
    fn new(endpoint: FakeEndpoint) -> Self {
        let input = Arc::new(FakeInput::new(endpoint.paced(FakePace::Stepped)));
        let port = SoundPort::new(Arc::new(NoDevices), Arc::clone(&input));
        Self { input, port, told: Arc::default(), ppm: 0.0 }
    }

    fn voice(&self) -> Voice {
        Voice::open(self, &key()).expect("the card opens")
    }

    fn streams(&self) -> bool {
        self.input.streaming(UMC202HD_ID)
    }

    /// Lets `blocks` more out and waits until the voice took them.
    fn say(&self, blocks: u64) {
        let before = self.told.done.lock().expect("no test panics with it").0;
        self.input.release(UMC202HD_ID, blocks);
        self.told.wait("the blocks are taken", |(taken, _)| taken >= before + blocks);
    }

    /// Waits until `count` streams of voices were closed.
    fn closed(&self, count: u64) {
        self.told.wait("the stream is closed", |(_, closed)| closed >= count);
    }
}

impl VoiceSource for Bench {
    fn cards(&self) -> Vec<VoiceCard> {
        self.port.cards()
    }

    fn open(&self, key: &str) -> Result<VoiceOpened, SoundError> {
        Ok(match VoiceSource::open(&self.port, key)? {
            VoiceOpened::Recorded => VoiceOpened::Recorded,
            VoiceOpened::Stream(SoundOpened { stream, source }) => {
                let closing = Closing(Arc::clone(&self.told));
                let stream = Box::new(Watched { stream, ppm: self.ppm, is_given: false, closing });
                VoiceOpened::Stream(SoundOpened { stream, source })
            }
        })
    }
}

fn key() -> String {
    format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")
}

/// The moment of the film `ms` milliseconds in.
fn at(ms: u64) -> ClipSpan {
    ClipSpan::new(ms * 1_000_000)
}

fn until(voice: &mut Voice, ms: u64) -> Vec<f32> {
    voice.until(at(ms)).expect("a voice has every sample")
}

/// The left side of `sound`.
fn left(sound: &[f32]) -> Vec<f32> {
    sound.iter().step_by(2).copied().collect()
}

/// How many samples of `side` are heard up to its last one that is not silence.
fn heard(side: &[f32]) -> usize {
    side.iter().rposition(|sample| *sample != 0.0).map_or(0, |last| last + 1)
}

/// Whether `side` sounds all along: the noise of the card has no 100 samples of silence.
fn sounds(side: &[f32]) -> bool {
    side.chunks(100).all(|some| some.iter().any(|sample| *sample != 0.0))
}

/// Waits until `voice` says that its card went away.
fn gone(voice: &mut Voice) {
    let deadline = Instant::now() + WAIT_MAX;
    while voice.level() != Err(VoiceLost::Gone) {
        assert!(Instant::now() < deadline, "the voice does not say that its card is gone");
        std::thread::yield_now();
    }
}

fn is_silent(sound: &[f32]) -> bool {
    sound.iter().all(|sample| *sample == 0.0)
}

#[test]
fn nothing_listens_before_the_voice_and_after_it() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let cards = bench.cards();
    let [card] = cards.as_slice() else { panic!("one card: {cards:?}") };
    assert_eq!((card.key.clone(), card.is_recorded), (key(), false), "the card is listed");
    assert_eq!(bench.input.opens(), 0, "listing opens nothing");

    let mut voice = bench.voice();
    assert!(bench.streams(), "it listens");
    assert_eq!(bench.input.open_modes(UMC202HD_ID), [Mode::Shared], "beside the other programs");
    bench.say(2);
    assert!(voice.level().expect("the card is there").get() > 0, "its noise has a level");
    assert_eq!(voice.level().expect("the card is there").get(), 0, "nothing came since");

    drop(voice);
    bench.closed(1);
    assert!(!bench.streams(), "nothing listens after it");
    assert_eq!(bench.input.opens(), 1, "one stream in all");
}

/// Where in the film the silent block of a card `ppm` off is heard after 10 minutes, and where it should be, in samples.
fn after_ten_minutes(ppm: f64) -> (usize, f64) {
    /// The block without sound, of 100 ms each.
    const SILENT: u64 = 5_990;
    /// Seconds of the film.
    const FILM: u64 = 600;
    let mut card = FakeEndpoint::umc202hd().exclusive_only().with_step(SILENT, FakeStep::Silent);
    card.formats = vec![Format::int(8_000, 1, Container::bounded(16), 16)];
    card.periods = Periods { default: Nanos::new(100_000_000), min: Nanos::new(3_000_000) };
    let mut bench = Bench::new(card);
    bench.ppm = ppm;
    let mut voice = bench.voice();

    // a little ahead of the film, so that nothing is waited for
    bench.say(3);
    let mut end = Vec::new();
    for second in 1..=FILM {
        bench.say(10);
        let sound = until(&mut voice, second * 1_000);
        assert_eq!(sound.len(), 2 * RATE, "a second of sound at {second} s");
        if second + 1 >= FILM {
            end.extend(sound);
        }
    }
    let sides = end.chunks_exact(2).all(|sides| sides.first() == sides.last());
    assert!(sides, "one channel sounds on both sides");
    let end = left(&end);
    let gap = end.windows(200).position(|some| some.iter().all(|sample| *sample == 0.0));
    let silent_at = SILENT as f64 / 10.0 / (1.0 + ppm / 1e6) * RATE as f64;
    (gap.expect("the silent block is on the film") + 598 * RATE, silent_at)
}

#[test]
fn a_fast_card_stays_in_step_for_ten_minutes() {
    let (heard, meant) = after_ten_minutes(200.0);
    assert!((heard as f64 - meant).abs() < 96.0, "within 2 ms: heard at {heard}, meant at {meant}");
}

#[test]
fn a_slow_card_stays_in_step_for_ten_minutes() {
    let (heard, meant) = after_ten_minutes(-200.0);
    assert!((heard as f64 - meant).abs() < 96.0, "within 2 ms: heard at {heard}, meant at {meant}");
}

#[test]
fn a_card_unplugged_leaves_silence_of_the_right_length() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut voice = bench.voice();
    bench.say(110);
    let mut film = until(&mut voice, 1_000);
    bench.say(100);
    film.extend(until(&mut voice, 2_000));
    bench.say(90);
    bench.input.unplug(UMC202HD_ID).expect("it is there");
    gone(&mut voice);
    film.extend(until(&mut voice, 5_000));

    assert_eq!(film.len(), 5 * 2 * RATE, "five seconds in all");
    let film = left(&film);
    assert!(heard(&film).abs_diff(3 * RATE) <= 4, "three seconds of voice: {}", heard(&film));
    assert!(film.get(..3 * RATE - 100).is_some_and(sounds), "without a hole");
    assert_eq!(voice.level(), Err(VoiceLost::Gone), "and the voice says so");
    let after = until(&mut voice, 6_000);
    assert_eq!((after.len(), is_silent(&after)), (2 * RATE, true), "it goes on in silence");
}

#[test]
fn a_muted_voice_is_silence_of_the_same_length() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut voice = bench.voice();
    bench.say(50);
    voice.mute(true);
    voice.level().expect("the card is there");
    bench.say(50);
    assert!(voice.level().expect("the card is there").get() > 0, "the person sees that the card hears them");
    voice.mute(false);
    bench.say(60);
    let film = until(&mut voice, 1_500);

    assert_eq!(film.len(), 3 * RATE, "every sample is there");
    let film = left(&film);
    let part = |from: usize, to: usize| film.get(from * RATE / 1_000..to * RATE / 1_000).expect("in the film");
    assert!(sounds(part(0, 499)), "heard before");
    // a curve reaches two samples past the edge of a block; the first block after the mute began within it
    assert!(is_silent(part(501, 1_009)), "nothing of what was said meanwhile");
    assert!(sounds(part(1_011, 1_500)), "heard after");
}

#[test]
fn a_full_ring_loses_sound_and_no_time() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut voice = bench.voice();
    bench.say(500);
    let film = until(&mut voice, 4_900);
    assert_eq!(film.len(), 49 * 2 * RATE / 10, "all of the time");
    let film = left(&film);
    assert!(heard(&film).abs_diff(2 * RATE) <= 4, "as much as the ring holds: {}", heard(&film));

    bench.say(100);
    let after = left(&until(&mut voice, 5_900));
    // the last block before had found no room
    let from = after.iter().position(|sample| *sample != 0.0).expect("the voice is back");
    assert!(from.abs_diff(RATE / 10) <= 4, "at its own time: {from}");
    assert!(after.get(from + 4..).is_some_and(sounds), "and stays");
}

#[test]
fn a_break_of_the_film_is_not_on_it() {
    // heard: 2 s before the film, 0.9 s in its break; the film itself is silent
    let silent = (200..310).chain(400..520);
    let card = silent.fold(FakeEndpoint::umc202hd(), |card, block| card.with_step(block, FakeStep::Silent));
    let bench = Bench::new(card);
    let mut voice = bench.voice();
    bench.say(200);
    voice.go_on(at(0));
    bench.say(110);
    let first = until(&mut voice, 1_000);
    assert_eq!((first.len(), is_silent(&first)), (2 * RATE, true), "nothing from before the film");
    bench.say(90);
    voice.go_on(at(1_000));
    bench.say(60);
    let second = until(&mut voice, 1_500);
    assert_eq!((second.len(), is_silent(&second)), (RATE, true), "nothing from the break");
}

#[test]
fn a_card_opened_again_goes_on_where_the_film_stands() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut voice = bench.voice();
    bench.say(1);
    voice.go_on(at(57_000));
    bench.say(110);
    let sound = until(&mut voice, 58_000);
    assert_eq!(sound.len(), 2 * RATE, "one second, not 58");
    assert!(sounds(&left(&sound).split_off(RATE / 50)), "and it is heard");
}

#[test]
fn of_many_channels_the_first_two_are_heard() {
    let format = Format::int(48_000, 4, Container::bounded(32), 24);
    let mut card = FakeEndpoint::umc202hd().exclusive_only();
    card.formats = vec![format];
    let bench = Bench::new(card);
    let mut voice = bench.voice();
    bench.say(3);
    let sound = until(&mut voice, 20);

    let given = fake_samples(format, 0, 960);
    let frames = given.chunks_exact(16).map(|frame| frame.chunks_exact(4).take(2));
    let whole = |bytes: &[u8]| i32::from_le_bytes(bytes.try_into().expect("four bytes")) as f32 / 2_147_483_648.0;
    let meant: Vec<f32> = frames.flatten().map(whole).collect();
    assert_eq!(sound.len(), meant.len(), "20 ms");
    let off = sound.iter().zip(&meant).map(|(sound, meant)| (sound - meant).abs()).fold(0.0, f32::max);
    assert!(off < 1e-2, "each sample is the card's own: off by {off}");
}

#[test]
fn a_card_that_records_opens_no_second_stream() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    block_on(HubPort::open(&bench.port, &key())).expect("connects");
    let recording = bench.port.sound(&key()).expect("connected").open().expect("records");
    assert!(bench.cards().iter().all(|card| card.is_recorded), "the list says so");

    let mut voice = bench.voice();
    assert!(voice.is_recorded(), "its take has the voice");
    assert_eq!(bench.input.opens(), 1, "the recording's stream alone");
    assert_eq!(voice.level().expect("nothing is lost").get(), 0, "the lane has the level");
    let sound = until(&mut voice, 1_000);
    assert_eq!((sound.len(), is_silent(&sound)), (2 * RATE, true), "the lane has the sound");

    drop(recording);
    assert!(bench.cards().iter().all(|card| !card.is_recorded), "the card is free again");
    assert!(!bench.voice().is_recorded(), "and is heard itself");
}

#[test]
fn a_card_another_program_uses_is_not_taken_from_it() {
    let card = FakeEndpoint::umc202hd().used_by(7, "phone");
    let shared = Bench::new(card.clone());
    let voice = shared.voice();
    let sessions = shared.input.state(UMC202HD_ID).expect("told").sessions;
    assert!(sessions.iter().all(|session| session.state == SessionState::Active), "both hear it: {sessions:?}");
    drop(voice);

    let mut held = card.clone();
    held.held = true;
    for card in [card.exclusive_only(), held] {
        let bench = Bench::new(card);
        let Err(VoiceLost::Card(error)) = Voice::open(&bench, &key()) else {
            panic!("the card is taken")
        };
        assert!(error.to_string().contains("phone"), "the program has a name: {error}");
        assert_eq!(bench.input.opens(), 0, "nothing was opened");
    }
}

#[test]
fn a_film_takes_the_card_over_from_the_menu() {
    let shared = Bench::new(FakeEndpoint::umc202hd());
    let menu = shared.voice();
    let film = shared.voice();
    drop(menu);
    shared.closed(1);
    assert!(shared.streams(), "the film goes on without the menu");
    drop(film);

    let alone = Bench::new(FakeEndpoint::umc202hd().exclusive_only());
    drop(alone.voice());
    // the port waits for the menu's thread, on a busy PC more than once
    let deadline = Instant::now() + WAIT_MAX;
    let film = loop {
        match Voice::open(&alone, &key()) {
            Ok(film) => break film,
            Err(error) => assert!(Instant::now() < deadline, "the menu keeps the card: {error}"),
        }
    };
    assert!(!film.is_recorded(), "a voice that is just closing is no recording");
    let Err(VoiceLost::Card(error)) = Voice::open(&alone, &key()) else {
        panic!("only one can have it")
    };
    assert!(error.to_string().contains("another video"), "it says who has it: {error}");
    assert!(alone.cards().iter().all(|card| !card.is_recorded), "no recording has it");
}

#[test]
fn a_voice_is_heard_beside_a_listener_and_leaves_it() {
    // the system shares the first card: the preview and the voice have a stream each. The second one has a single stream
    for (card, opens) in [(FakeEndpoint::umc202hd(), 2), (FakeEndpoint::umc202hd().exclusive_only(), 1)] {
        beside_a_listener(card, opens);
    }
}

fn beside_a_listener(card: FakeEndpoint, opens: u32) {
    let bench = Bench::new(card);
    block_on(HubPort::open(&bench.port, &key())).expect("connects");
    let source = SourceRefOwned { role: RoleOwned(cut_text("mic")), path: cut_text("") };
    let readings = bench.port.sound(&key()).expect("connected");
    let readings = readings.readings(source, Arc::new(|| SessionTime::new(SessionSpan::new(0))));
    let preview = block_on(readings.follow(Millis::new(20), false)).expect("followed");
    assert_eq!(bench.input.opens(), 1, "the preview listens");

    let voice = bench.voice();
    assert!(!voice.is_recorded(), "a preview is no recording");
    assert_eq!(bench.input.opens(), opens, "the streams of the card");
    drop(voice);
    bench.closed(1);
    assert!(bench.streams(), "the preview goes on");
    drop(preview);
}
