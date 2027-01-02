//! A sound card read for its levels without a recording (REC-13), the format of a card nobody has set (REC-14) or
//! that was used before (REC-22), and a listing the system denies (REC-7).

use eventfull_audio_in::{
    AudioInput, Captured, EndpointOwned, FakeEndpoint, FakeInput, FakePace, FakeStream, Format, HolderOwned, NoticeOwned, Period,
    ProbeOwned, RefusalOwned, SessionOwned, SessionState, StateOwned, UMC202HD_ID,
};
use exact_units::Fixed;
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sw_api::sw_api_types::{RoleOwned, SessionSpan, SessionTime, SourceRefOwned};
use sw_api::sw_session_api::{ChannelReadingOwned, InputBlock, InputFormat, InputInfoOwned, InputRate, InputState, SourceReadingOwned};
use sw_devices::{
    DefaultRate, HubPort, InputReadings, NoDevices, ReadingsError, SOUND_KEY_PREFIX, SessionNow, Sound, SoundError, SoundInput, SoundPort,
};
use wire_weaver::call::ItemStream;
use wire_weaver::shrink_wrap::MaxLen;
use ww_si::{Count, Millis};

/// Longest a test waits for a reading or a state: far past the linger of a stream and any load.
pub(crate) const WAIT_MAX: Duration = Duration::from_secs(60);
/// Time between two readings: one window of the meter.
const EVERY: Millis<u32> = Millis::new(20);
/// Blocks of 10 ms in one window of the meter.
const WINDOW_BLOCKS: u64 = 2;
/// What the session's clock says in these tests.
const NOW: i64 = 7_000;

/// A sound card connected through the port.
pub(crate) struct Bench {
    pub(crate) input: Arc<FakeInput>,
    /// Kept as long as its card is open.
    _port: SoundPort<FakeInput>,
    /// The rate of a card nobody has set.
    default_rate: DefaultRate,
    pub(crate) sound: Arc<dyn SoundInput>,
}

impl Bench {
    /// `endpoint` as a card that can only be opened alone, whose blocks come as the test lets them out.
    fn new(endpoint: FakeEndpoint) -> Self {
        Self::with(endpoint.exclusive_only(), |port| port)
    }

    /// `endpoint` behind the port as `made`.
    pub(crate) fn with(endpoint: FakeEndpoint, made: impl FnOnce(SoundPort<FakeInput>) -> SoundPort<FakeInput>) -> Self {
        let input = Arc::new(FakeInput::new(endpoint.paced(FakePace::Stepped)));
        let default_rate = DefaultRate::default();
        let port = made(SoundPort::new(Arc::new(NoDevices), Arc::clone(&input)).with_default_rate(default_rate.clone()));
        let key = format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}");
        block_on(port.open(&key)).expect("opens");
        let sound = port.sound(&key).expect("open");
        Self { input, _port: port, default_rate, sound }
    }

    pub(crate) fn readings(&self) -> Arc<dyn InputReadings> {
        let now: SessionNow = Arc::new(|| SessionTime::new(SessionSpan::new(NOW)));
        Arc::clone(&self.sound).readings(source(), now)
    }

    pub(crate) fn info(&self) -> InputInfoOwned {
        block_on(self.readings().info()).expect("told")
    }

    pub(crate) fn follow(&self, take_over: bool) -> ItemStream<SourceReadingOwned> {
        block_on(self.readings().follow(EVERY, take_over)).expect("followed")
    }

    /// Lets one window of sound out.
    pub(crate) fn window(&self) {
        self.input.release(UMC202HD_ID, WINDOW_BLOCKS);
    }

    pub(crate) fn streams(&self) -> bool {
        self.input.streaming(UMC202HD_ID)
    }
}

fn source() -> SourceRefOwned {
    SourceRefOwned {
        role: RoleOwned(MaxLen::new("mic".to_owned()).expect("short")),
        path: MaxLen::new(String::new()).expect("short"),
    }
}

/// The next reading of `readings`; `None` when none comes within `limit`.
fn next_within(readings: &mut ItemStream<SourceReadingOwned>, limit: Duration) -> Option<SourceReadingOwned> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().expect("a runtime");
    let next = runtime.block_on(async { tokio::time::timeout(limit, readings.next()).await }).ok()?;
    Some(next.expect("the readings go on").expect("no refusal"))
}

/// The next reading of `readings`, waited for at most [WAIT_MAX].
pub(crate) fn next(readings: &mut ItemStream<SourceReadingOwned>) -> SourceReadingOwned {
    next_within(readings, WAIT_MAX).expect("a reading in time")
}

/// The next reading of `readings` whose input stands at `state`.
pub(crate) fn next_at(readings: &mut ItemStream<SourceReadingOwned>, state: InputState) -> SourceReadingOwned {
    let deadline = Instant::now() + WAIT_MAX;
    loop {
        let reading = next(readings);
        if reading.state == state {
            return reading;
        }
        assert!(Instant::now() < deadline, "no reading at {state:?}: {reading:?}");
    }
}

/// Waits until `done`, at most [WAIT_MAX].
pub(crate) fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT_MAX;
    while !done() {
        assert!(Instant::now() < deadline, "{what}: not within {WAIT_MAX:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(crate) fn asked(rate: u64, bits: u8) -> InputFormat {
    InputFormat {
        rate: InputRate::new(rate * 1_000),
        bits: Some(Count::new(bits)),
        block: InputBlock::Default,
    }
}

/// The card with only its formats at `rates`.
fn card_at(rates: &[u32]) -> FakeEndpoint {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.formats.retain(|format| rates.contains(&format.rate.get()));
    endpoint
}

#[test]
fn a_free_card_gives_its_levels_without_a_recording() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    assert_eq!(bench.info().state, InputState::Closed, "nobody listens");
    assert_eq!(bench.input.opens(), 0, "asking what it is opens nothing");

    let mut readings = bench.follow(false);
    bench.window();
    let reading = next(&mut readings);

    assert_eq!((reading.source, reading.state), (source(), InputState::Listening), "it is read");
    assert_eq!(reading.at, SessionTime::new(SessionSpan::new(NOW)), "at the session's time");
    assert_eq!(reading.over, SessionSpan::new(20_000_000), "over one window");
    assert_eq!(reading.channels.len(), 2, "both channels");
    let sound = |channel: &ChannelReadingOwned| matches!(channel, ChannelReadingOwned::Level { .. });
    assert!(reading.channels.iter().all(sound), "levels of sound: {:?}", reading.channels);
    assert_eq!(bench.info().state, InputState::Listening, "the input says so too");
    drop(readings);
    bench.default_rate.set(Fixed::new(96_000));
    assert_eq!(
        bench.info().format,
        Some(asked(96_000, 24)),
        "listening chose no format, so the setting still counts"
    );
}

#[test]
fn readings_come_as_far_apart_as_asked() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut readings = block_on(bench.readings().follow(Millis::new(60), false)).expect("followed");

    // the meter keeps only its newest window, so a busy thread may miss some
    let deadline = Instant::now() + WAIT_MAX;
    let reading = loop {
        assert!(Instant::now() < deadline, "no reading within {WAIT_MAX:?}");
        bench.window();
        if let Some(reading) = next_within(&mut readings, Duration::from_millis(10)) {
            break reading;
        }
    };

    assert!(reading.over >= SessionSpan::new(60_000_000), "over three windows: {:?}", reading.over);
}

#[test]
fn all_who_listen_share_one_stream_that_closes_after_the_last() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut first = bench.follow(false);
    let mut second = bench.follow(false);
    bench.window();
    assert_eq!(next(&mut first).state, InputState::Listening, "the first reads");
    assert_eq!(next(&mut second).state, InputState::Listening, "the second reads");
    assert_eq!(bench.input.opens(), 1, "one stream for both");

    drop(first);
    bench.window();
    assert_eq!(next(&mut second).state, InputState::Listening, "the second goes on");
    assert!(bench.streams(), "the stream is still open");

    drop(second);
    until("the card is let go", || !bench.streams());
    assert_eq!(bench.info().state, InputState::Closed, "nobody listens any more");
}

#[test]
fn a_card_another_program_uses_is_left_alone_until_it_is_free() {
    let bench = Bench::new(FakeEndpoint::umc202hd().used_by(4711, "Audacity"));
    let info = bench.info();
    assert_eq!(info.state, InputState::Held, "another program has it");
    let names: Vec<_> = info.users.iter().filter_map(|user| user.name.as_ref().map(|name| name.as_str())).collect();
    assert_eq!(names, ["Audacity"], "it is named");

    let mut readings = bench.follow(false);
    let reading = next(&mut readings);
    assert_eq!((reading.state, reading.channels.len()), (InputState::Held, 0), "held, so without levels");
    assert_eq!(bench.input.opens(), 0, "the program keeps the card");

    bench.input.set_sessions(UMC202HD_ID, Vec::new()).expect("the program ends");
    until("listens by itself", || bench.input.opens() == 1);
    bench.window();
    next_at(&mut readings, InputState::Listening);
}

#[test]
fn a_card_another_program_uses_is_taken_over_when_asked() {
    let bench = Bench::new(FakeEndpoint::umc202hd().used_by(4711, "Audacity"));

    let mut readings = bench.follow(true);
    bench.window();

    assert_eq!(next(&mut readings).state, InputState::Listening, "taken over");
    assert_eq!(bench.input.opens(), 1, "opened once");
}

#[test]
fn a_card_that_comes_back_in_use_is_not_taken_over_by_an_older_ask() {
    let bench = Bench::new(FakeEndpoint::umc202hd().used_by(4711, "a player"));
    bench.input.unplug(UMC202HD_ID).expect("unplugs");
    let mut readings = bench.follow(true);
    next_at(&mut readings, InputState::Absent);

    bench.input.plug(UMC202HD_ID).expect("plugs");

    next_at(&mut readings, InputState::Held);
    assert_eq!(bench.input.opens(), 0, "the program that has it now keeps it");
}

#[test]
fn a_recording_joins_the_stream_that_runs_and_leaves_it() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut readings = bench.follow(false);
    bench.window();
    next(&mut readings);

    let mut opened = bench.sound.open().expect("opens");
    opened.stream.start().expect("starts");
    bench.input.release(UMC202HD_ID, 2 * WINDOW_BLOCKS);
    let deadline = Instant::now() + WAIT_MAX;
    let mut blocks = 0;
    while blocks < 2 * WINDOW_BLOCKS {
        assert!(Instant::now() < deadline, "only {blocks} blocks came");
        if let Some(Captured::Block(_)) = opened.stream.next(Duration::from_millis(10)).expect("reads") {
            blocks += 1;
        }
    }
    let reading = next(&mut readings);
    assert_eq!(reading.state, InputState::Listening, "the levels go on; the session says that it records");
    assert_eq!(bench.input.opens(), 1, "the card did not close");

    drop(opened);
    bench.window();
    next_at(&mut readings, InputState::Listening);
    assert_eq!(bench.input.opens(), 1, "nor after the recording");
}

#[test]
fn an_unplugged_card_is_listened_to_again_once_it_is_back() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut readings = bench.follow(false);
    bench.window();
    next(&mut readings);

    bench.input.unplug(UMC202HD_ID).expect("unplugs");
    let gone = next_at(&mut readings, InputState::Absent);
    assert!(gone.channels.is_empty(), "no levels without the card: {:?}", gone.channels);
    assert_eq!(bench.info().state, InputState::Absent, "the input says so too");

    bench.input.plug(UMC202HD_ID).expect("plugs");
    until("listens again", || bench.input.opens() == 2);
    bench.window();
    next_at(&mut readings, InputState::Listening);
}

#[test]
fn a_card_without_the_default_rate_records_at_the_nearest_above_and_keeps_it() {
    let bench = Bench::new(card_at(&[44_100, 96_000, 192_000]));
    let info = bench.info();
    assert_eq!(info.format, Some(asked(96_000, 24)), "the nearest above 48 kHz");
    assert_eq!(info.second.map(Count::get), Some(768_000), "two channels of four bytes");

    bench.default_rate.set(Fixed::new(192_000));
    assert_eq!(bench.info().format, Some(asked(192_000, 24)), "the setting counts for a card nobody has set");

    let opened = bench.sound.open().expect("opens without a format chosen");
    assert_eq!(opened.stream.info().format.rate, Fixed::new(192_000), "recorded at the setting's rate");
    drop(opened);
    bench.default_rate.set(Fixed::new(44_100));
    assert_eq!(bench.info().format, Some(asked(192_000, 24)), "afterwards what was used last");
}

/// The card in use by a program that does not let it go.
fn held_card() -> FakeEndpoint {
    let mut endpoint = FakeEndpoint::umc202hd().used_by(4711, "a player");
    endpoint.held = true;
    endpoint
}

#[test]
fn a_recording_takes_the_card_from_the_program_that_uses_it() {
    let bench = Bench::new(FakeEndpoint::umc202hd().used_by(4711, "a player"));
    let opened = bench.sound.open().expect("the player lets it go");
    assert_eq!(opened.stream.info().format.rate, Fixed::new(48_000), "at the default rate");
}

#[test]
fn a_program_that_keeps_the_card_is_named_to_the_recording() {
    let bench = Bench::new(held_card());
    let refused = bench.sound.open();
    let Err(SoundError::Blocked(blocking)) = refused else {
        panic!("blocked: {:?}", refused.err())
    };
    let [NoticeOwned::Held { sessions }] = blocking.as_slice() else {
        panic!("held alone: {blocking:?}")
    };
    assert_eq!(sessions.iter().map(|session| session.name.as_str()).collect::<Vec<_>>(), ["a player"]);
}

#[test]
fn a_first_recording_that_does_not_open_leaves_the_card_to_the_default_rate() {
    let bench = Bench::new(held_card());
    assert!(bench.sound.open().is_err(), "another program keeps the card");
    bench.default_rate.set(Fixed::new(96_000));
    assert_eq!(bench.info().format, Some(asked(96_000, 24)), "nobody has set the card yet");
}

/// The formats told, by endpoint id, in their order.
type Told = Arc<Mutex<Vec<(String, InputFormat)>>>;

/// The card `endpoint`, used last at `last`, and what it is told to be used at from then on.
fn used_at(endpoint: FakeEndpoint, last: InputFormat) -> (Bench, Told) {
    let told = Told::default();
    let into = Arc::clone(&told);
    let formats = BTreeMap::from([(UMC202HD_ID.to_owned(), last)]);
    let bench = Bench::with(endpoint, |port| {
        port.with_formats(formats, move |id, format| into.lock().expect("unpoisoned").push((id.to_owned(), *format)))
    });
    (bench, told)
}

#[test]
fn a_card_records_at_what_it_was_used_at_before_a_restart() {
    let (bench, told) = used_at(FakeEndpoint::umc202hd(), asked(192_000, 24));
    assert_eq!(bench.info().format, Some(asked(192_000, 24)), "remembered");

    let opened = bench.sound.open().expect("opens");
    assert_eq!(opened.stream.info().format.rate, Fixed::new(192_000), "recorded at it");
    assert_eq!(bench.sound.missed(), None, "the card offers it");
    assert!(told.lock().expect("unpoisoned").is_empty(), "nothing changed, so nothing is told");
    drop(opened);

    block_on(bench.readings().set_format(asked(96_000, 24))).expect("chosen");
    let expected = [(UMC202HD_ID.to_owned(), asked(96_000, 24))];
    assert_eq!(*told.lock().expect("unpoisoned"), expected, "the new choice is told once");
}

#[test]
fn a_remembered_format_the_card_lost_gives_way_to_the_first_choice_and_says_so() {
    let (bench, told) = used_at(card_at(&[48_000, 96_000]), asked(192_000, 24));
    assert_eq!(bench.info().format, Some(asked(48_000, 24)), "the first choice");
    assert_eq!(bench.sound.missed(), Some(asked(192_000, 24)), "said before a recording");
    assert_eq!(bench.info().missed, Some(asked(192_000, 24)), "the input tells it");
    assert!(told.lock().expect("unpoisoned").is_empty(), "not used yet");

    drop(bench.sound.open().expect("opens"));
    let expected = [(UMC202HD_ID.to_owned(), asked(48_000, 24))];
    assert_eq!(*told.lock().expect("unpoisoned"), expected, "used at the first choice");
    assert_eq!(bench.sound.missed(), Some(asked(192_000, 24)), "still said after it");

    block_on(bench.readings().set_format(asked(48_000, 24))).expect("chosen");
    assert_eq!(bench.sound.missed(), None, "a choice of the person settles it, also of the format in use");
    assert_eq!(bench.info().missed, None, "the input tells it no more");
    assert_eq!(told.lock().expect("unpoisoned").len(), 1, "the format did not change");
}

#[test]
fn a_rate_chosen_while_somebody_listens_opens_the_card_at_it() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut readings = bench.follow(false);
    bench.window();
    next(&mut readings);

    block_on(bench.readings().set_format(asked(96_000, 24))).expect("chosen");

    assert_eq!(bench.input.opens(), 2, "opened again at the new rate");
    assert_eq!(bench.info().format, Some(asked(96_000, 24)), "and kept for the recordings");
    bench.window();
    next_at(&mut readings, InputState::Listening);
    let refused = block_on(bench.readings().set_format(asked(47_000, 24)));
    assert!(matches!(refused, Err(ReadingsError::NoSuchFormat)), "a rate the card lacks: {refused:?}");
    assert_eq!(bench.info().format, Some(asked(96_000, 24)), "the choice before stands");
}

#[test]
fn a_rate_the_output_of_the_card_holds_against_says_why_it_cannot_be_chosen() {
    let info = Bench::new(playing("a player")).info();
    assert_eq!(info.choices.len(), 6, "every rate is listed");
    assert!(!refuses(&info, 48_000), "the output plays at 48 kHz");
    assert!(refuses(&info, 96_000), "the output keeps the device from 96 kHz");
}

#[test]
fn a_sound_server_that_lets_the_device_go_keeps_no_rate_from_being_chosen() {
    let reserved = |endpoint: FakeEndpoint| {
        let mut endpoint = endpoint;
        // the session manager holds the reservation, another process streams
        endpoint.state.reserved = Some(HolderOwned {
            application: "PipeWire".to_owned(),
            device: String::new(),
            priority: -20,
            process: Some(1_966),
            process_name: "wireplumber".to_owned(),
        });
        Bench::new(endpoint).info()
    };
    assert!(!refuses(&reserved(playing("pipewire")), 96_000), "the server gives the whole device to a recording");
    assert!(refuses(&reserved(playing("a player")), 96_000), "a program that has the output itself does not");
}

/// The card while the process `name` plays through its output at 48 kHz.
fn playing(name: &str) -> FakeEndpoint {
    let mut endpoint = FakeEndpoint::umc202hd();
    let player = SessionOwned {
        process: 4711,
        name: name.to_owned(),
        state: SessionState::Active,
    };
    endpoint.state.same_device[0].sessions = vec![player];
    endpoint
}

/// Whether `rate` in hertz cannot be chosen now.
fn refuses(info: &InputInfoOwned, rate: u64) -> bool {
    let choice = info.choices.iter().find(|choice| choice.rate == InputRate::new(rate * 1_000)).expect("listed");
    choice.refused.is_some()
}

/// A card that is there but gives its probe to nobody, as `refusal` says.
struct Unprobed {
    card: FakeInput,
    refusal: RefusalOwned,
}

impl AudioInput for Unprobed {
    type Stream = FakeStream;

    fn backend(&self) -> &'static str {
        self.card.backend()
    }

    fn endpoints(&self) -> Result<Vec<EndpointOwned>, RefusalOwned> {
        self.card.endpoints()
    }

    fn probe(&self, _id: &str) -> Result<ProbeOwned, RefusalOwned> {
        Err(self.refusal.clone())
    }

    fn state(&self, id: &str) -> Result<StateOwned, RefusalOwned> {
        self.card.state(id)
    }

    fn open(&self, id: &str, format: Format, period: Period) -> Result<FakeStream, RefusalOwned> {
        self.card.open(id, format, period)
    }
}

#[test]
fn a_card_that_goes_while_it_is_asked_is_told_where_it_stands() {
    let state = |refusal: RefusalOwned| {
        let input = Unprobed { card: FakeInput::new(FakeEndpoint::umc202hd()), refusal };
        let port = SoundPort::new(Arc::new(NoDevices), Arc::new(input));
        let key = format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}");
        block_on(port.open(&key)).expect("opens");
        let now: SessionNow = Arc::new(|| SessionTime::new(SessionSpan::new(NOW)));
        let readings = port.sound(&key).expect("open").readings(source(), now);
        block_on(readings.info()).map(|info| info.state)
    };
    assert!(matches!(state(RefusalOwned::EndpointGone), Ok(InputState::Absent)), "unplugged meanwhile");
    assert!(matches!(state(RefusalOwned::InUse), Ok(InputState::Held)), "taken meanwhile");
    let fault = RefusalOwned::Unsupported { what: "sound".to_owned() };
    assert!(state(fault).is_err(), "a fault stays one");
}

/// A sound backend that refuses everything alike.
struct Refusing(RefusalOwned);

impl AudioInput for Refusing {
    type Stream = FakeStream;

    fn backend(&self) -> &'static str {
        "refusing"
    }

    fn endpoints(&self) -> Result<Vec<EndpointOwned>, RefusalOwned> {
        Err(self.0.clone())
    }

    fn probe(&self, _id: &str) -> Result<ProbeOwned, RefusalOwned> {
        Err(self.0.clone())
    }

    fn state(&self, _id: &str) -> Result<StateOwned, RefusalOwned> {
        Err(self.0.clone())
    }

    fn open(&self, _id: &str, _format: Format, _period: Period) -> Result<FakeStream, RefusalOwned> {
        Err(self.0.clone())
    }
}

#[test]
fn a_listing_the_system_denies_says_so_and_another_refusal_is_told_in_words() {
    let listed = |refusal: RefusalOwned| {
        let port = SoundPort::new(Arc::new(NoDevices), Arc::new(Refusing(refusal)));
        block_on(port.devices()).expect("lists").sources.sound
    };

    assert_eq!(listed(RefusalOwned::ConsentDenied), Sound::Denied, "a privacy setting is in the way");
    let other = RefusalOwned::Unsupported { what: "sound".to_owned() };
    assert_eq!(listed(other.clone()), Sound::Off(other.to_string()), "any other refusal in its words");
}
