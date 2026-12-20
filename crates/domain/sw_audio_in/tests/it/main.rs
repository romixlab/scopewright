//! The panel's model over the real command API behind its gate and eventfull's fake UMC202HD listed beside a hub in
//! memory: what it reads is what the card says, and what it asks reaches the card.

mod take;
mod words;

use eventfull_audio_in::{
    Consent, Container, FakeEndpoint, FakeInput, Format, Gain, NoticeOwned, Period, ProbeCause, StopCauseOwned, UMC202HD_ID,
};
use futures_lite::future::block_on;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned};
use sw_api::sw_devices_api::Hub as _;
use sw_audio_in::{Act, Acted, Phase, Reach, Readings};
use sw_commands::{Clock as _, Commands, SystemClock, Threads};
use sw_devices::{FakeHub, SOUND_KEY_PREFIX, SoundPort};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The role the card is bound to.
const ROLE: &str = "audio0";

/// What the UMC202HD delivers at 96 kHz.
const AT_96K: Format = Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3);

/// Longest a test waits for a recording's blocks: far past any load.
const WAIT_MAX: Duration = Duration::from_secs(60);

/// A session of the person with the fake card `endpoint` under [ROLE] when `connected`, its library in a scratch
/// folder.
struct Bench {
    api: sw_api::Caller,
    input: Arc<FakeInput>,
    _root: tempfile::TempDir,
}

impl Bench {
    fn new(endpoint: FakeEndpoint, connected: bool) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        let root = tempfile::tempdir().expect("a scratch folder");
        commands.use_folders(sw_paths::Folders::under(root.path().to_owned()));
        let input = Arc::new(FakeInput::new(endpoint));
        commands.use_hub(Arc::new(SoundPort::new(Arc::new(FakeHub::new()), Arc::clone(&input))));
        let api = commands.caller();
        if connected {
            let (cx, role) = (CallContext::local(), RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short")));
            let key = DeviceKeyOwned(MaxLen::new(format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")).expect("short"));
            block_on(api.hub().bind(&cx, role.clone(), key)).expect("the card is found");
            block_on(api.hub().connect(&cx, role)).expect("bound");
        }
        Self { api, input, _root: root }
    }

    fn reach(&self) -> Reach {
        block_on(sw_audio_in::read::card(self.api.clone(), ROLE.to_owned())).expect("reads")
    }

    fn card(&self) -> sw_audio_in::Card {
        match self.reach() {
            Reach::Up(card) => *card,
            Reach::Absent => panic!("the card is connected"),
        }
    }

    fn readings(&self) -> Readings {
        block_on(sw_audio_in::read::readings(self.api.clone(), ROLE.to_owned()))
            .expect("reads")
            .expect("connected")
    }

    fn act(&self, act: Act) -> Result<Acted, String> {
        block_on(sw_audio_in::act::act(self.api.clone(), ROLE.to_owned(), act))
    }
}

#[test]
fn a_role_with_no_device_is_absent_and_waits() {
    let bench = Bench::new(FakeEndpoint::umc202hd(), false);

    assert_eq!(bench.reach(), Reach::Absent);
    assert_eq!(Phase::of(&Reach::Absent, None, false), Phase::NoCard);
    let refused = bench.act(Act::Mute(true));
    assert_eq!(refused, Err("no device is connected".to_owned()));
}

#[test]
fn the_card_reads_as_it_says_with_when_it_was_probed() {
    let bench = Bench::new(FakeEndpoint::umc202hd(), true);

    let card = bench.card();

    assert_eq!(card.probe.endpoint.id, UMC202HD_ID);
    assert_eq!(card.probed.map(|probed| (probed.count.get(), probed.cause)), Some((1, ProbeCause::First)));
    assert_eq!((card.format, card.period), (None, Period::Default));
    assert_eq!(Phase::of(&Reach::Up(Box::new(card)), None, false), Phase::Idle);
}

/// A card of the session's own sound port is served here: its settings pages open on this PC.
#[test]
fn a_card_of_the_sessions_sound_port_is_served_here() {
    let bench = Bench::new(FakeEndpoint::umc202hd(), true);

    assert_eq!(bench.card().here, Some(true));
}

#[test]
fn settings_gain_mute_and_a_probe_reach_the_card() {
    let bench = Bench::new(FakeEndpoint::umc202hd(), true);
    bench.card();

    assert_eq!(bench.act(Act::Format(Some(AT_96K))), Ok(Acted::Set));
    assert_eq!(bench.act(Act::Period(Period::Minimum)), Ok(Acted::Set));
    assert_eq!(bench.act(Act::Gain { gain: Gain::try_new(-6.0).expect("finite"), channel: None }), Ok(Acted::Set));
    assert_eq!(bench.act(Act::Mute(true)), Ok(Acted::Set));
    let probed = bench.act(Act::Probe).expect("probes");

    assert!(matches!(probed, Acted::Probed(_)), "{probed:?}");
    let card = bench.card();
    assert_eq!((card.format, card.period), (Some(AT_96K), Period::Minimum));
    assert_eq!(card.state.mute, Some(true));
    assert_eq!(card.state.volume.map(|volume| volume.master), Some(Gain::try_new(-6.0).expect("finite")));
    assert_eq!(card.probed.map(|probed| (probed.count.get(), probed.cause)), Some((2, ProbeCause::Asked)));
    assert!(card.notices.iter().any(|notice| matches!(notice, NoticeOwned::Muted)), "{:?}", card.notices);
}

#[test]
fn a_gain_the_card_refuses_says_why() {
    let bench = Bench::new(FakeEndpoint::umc202hd(), true);

    let refused = bench.act(Act::Gain { gain: Gain::try_new(6.0).expect("finite"), channel: None });

    assert!(refused.as_ref().is_err_and(|why| why.contains("dB")), "{refused:?}");
}

#[test]
fn record_and_stop_take_the_cards_samples_and_its_readings_follow() {
    let bench = Bench::new(FakeEndpoint::umc202hd(), true);
    bench.act(Act::Format(Some(AT_96K))).expect("set");
    assert_eq!(bench.readings(), Readings::default(), "nothing recorded yet");

    assert_eq!(bench.act(Act::Record), Ok(Acted::Recording));
    let deadline = Instant::now() + WAIT_MAX;
    while bench.readings().counters.is_none_or(|counters| counters.blocks.get() < 3) {
        assert!(Instant::now() < deadline, "blocks within {WAIT_MAX:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
    let running = bench.readings();
    assert!(running.running());
    assert!(running.clock.is_some());
    assert_eq!(running.take.as_ref().map(|take| take.number.get()), Some(1), "the role's first take");
    assert_eq!(Phase::of(&bench.reach(), Some(&running), false), Phase::Recording);

    assert_eq!(bench.act(Act::Stop), Ok(Acted::Stopped));

    let after = bench.readings();
    assert!(!after.running(), "{:?}", after.counters);
    assert_eq!(after.counters.and_then(|counters| counters.stopped), Some(StopCauseOwned::Caller));
    assert_eq!(bench.input.watches(), 1, "the card follows the system's changes");
}

#[test]
fn a_stream_the_device_ended_stays_stopped_until_the_card_comes_back() {
    let mut readings = Readings::default();
    let bench = Bench::new(FakeEndpoint::umc202hd(), true);
    bench.act(Act::Format(Some(AT_96K))).expect("set");
    bench.act(Act::Record).expect("records");
    let deadline = Instant::now() + WAIT_MAX;
    while readings.counters.is_none() {
        assert!(Instant::now() < deadline, "counted within {WAIT_MAX:?}");
        readings = bench.readings();
    }
    let mut counters = readings.counters.take().expect("counted");
    counters.stopped = Some(StopCauseOwned::DeviceGone);
    let gone = Readings { counters: Some(counters), ..readings };

    assert_eq!(Phase::of(&Reach::Absent, Some(&gone), false), Phase::Stopped);
    assert_eq!(Phase::of(&bench.reach(), Some(&gone), false), Phase::Stopped);
    assert_eq!(Phase::of(&bench.reach(), Some(&gone), true), Phase::Probing);
    bench.act(Act::Stop).expect("stops");
}

#[test]
fn what_keeps_a_recording_from_starting_blocks() {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.state.consent = Consent::Denied;
    let bench = Bench::new(endpoint, true);

    assert_eq!(Phase::of(&bench.reach(), None, false), Phase::Blocked);
    assert_eq!(bench.act(Act::Format(Some(AT_96K))), Ok(Acted::Set));
    let refused = bench.act(Act::Record);
    assert!(refused.is_err(), "{refused:?}");
}
