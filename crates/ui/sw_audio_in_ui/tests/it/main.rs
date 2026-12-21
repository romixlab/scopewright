//! The audio input panel, headless through `egui_kittest`, over the real command API behind its gate and eventfull's
//! fake UMC202HD listed beside a hub in memory: what the person picks and clicks reaches the card, Record and Stop
//! record it, and each of the seven states of the design draws as its snapshot. On a PC no backend serves it says why.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG files under `tests/snapshots/`.

mod no_backend;
mod states;
mod toasts;

use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::{Consent, Container, FakeEndpoint, FakeInput, Format, Gain, SessionOwned, SessionState, UMC202HD_ID};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned};
use sw_api::sw_devices_api::Hub as _;
use sw_audio_in::{Act, Card, Reach};
use sw_audio_in_ui::AudioInPanel;
use sw_commands::{Clock as _, Commands, SystemClock, Threads};
use sw_devices::{FakeHub, SOUND_KEY_PREFIX, SoundPort};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The role the card is bound to.
const ROLE: &str = "audio0";

/// What the UMC202HD delivers at 96 kHz.
const AT_96K: Format = Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3);

/// The panel's size in the snapshots and the tests: the dock's view of the design.
const SIZE: egui::Vec2 = vec2(720.0, 900.0);

/// The panel's size in the tests that click: every fold in view, so a click lands.
const TALL: egui::Vec2 = vec2(720.0, 2000.0);

/// Most frames a test waits for a condition: far more than a request through the session's threads takes.
const STEPS_MAX: usize = 10_000;

/// A level in decibels.
fn db(level: f32) -> Gain {
    Gain::try_new(level).expect("finite")
}

/// A session of the person with the fake card `endpoint` under [`ROLE`], its library in a scratch folder.
struct Bench {
    api: sw_api::Caller,
    _root: tempfile::TempDir,
}

impl Bench {
    fn new(endpoint: FakeEndpoint) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        let root = tempfile::tempdir().expect("a scratch folder");
        commands.use_folders(sw_paths::Folders::under(root.path().to_owned()));
        let mut input = FakeInput::new(endpoint);
        input.endpoints.push(second());
        let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(input));
        commands.use_hub(Arc::new(port));
        let api = commands.caller();
        let (cx, role) = (CallContext::local(), RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short")));
        let key = DeviceKeyOwned(MaxLen::new(format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")).expect("short"));
        block_on(api.hub().bind(&cx, role.clone(), key)).expect("the card is found");
        block_on(api.hub().connect(&cx, role)).expect("bound");
        Self { api, _root: root }
    }

    /// The card as an agent reads it.
    fn card(&self) -> Card {
        match block_on(sw_audio_in::read::card(self.api.clone(), ROLE.to_owned())).expect("reads") {
            Reach::Up(card) => *card,
            Reach::Absent => panic!("the card is connected"),
        }
    }

    /// Asks `act` of the card as an agent does.
    fn act(&self, act: Act) {
        block_on(sw_audio_in::act::act(self.api.clone(), ROLE.to_owned(), act)).expect("the card takes it");
    }

    /// The panel, settled; its calls run on a manual runtime, settled at the start of each frame.
    fn panel(&self) -> Harness<'static, AudioInPanel> {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let panel = AudioInPanel::new(self.api.clone().promises(runtime), ROLE.to_owned());
        let mut h = sw_ui_testkit::settled(TALL, manual, AudioInPanel::ui, panel);
        ve_theme::setup(&h.ctx);
        h.run_steps(6);
        h
    }
}

/// The UMC202HD's other input, an endpoint of its own.
fn second() -> FakeEndpoint {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.endpoint.id = "umc-second".to_owned();
    endpoint.endpoint.name = "IN 2".to_owned();
    endpoint
}

/// The UMC202HD with its gain at −12 dB on both channels.
fn turned_down() -> FakeEndpoint {
    let mut endpoint = FakeEndpoint::umc202hd();
    if let Some(volume) = &mut endpoint.state.volume {
        volume.master = db(-12.0);
        volume.channels = vec![db(-12.0); 2];
    }
    endpoint
}

/// The UMC202HD held by Teams, with the privacy setting denying desktop programs the microphone.
fn blocked() -> FakeEndpoint {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.held = true;
    endpoint.state.sessions = vec![SessionOwned {
        process: 9120,
        name: "ms-teams.exe".to_owned(),
        state: SessionState::Active,
    }];
    endpoint.state.consent = Consent::Denied;
    endpoint
}

/// Runs frames until `done` holds of the harness.
fn until<S>(h: &mut Harness<'_, S>, what: &str, done: impl Fn(&Harness<'_, S>) -> bool) {
    for _ in 0..STEPS_MAX {
        if done(h) {
            return;
        }
        h.step();
    }
    panic!("{what}: not within {STEPS_MAX} frames");
}

/// Runs frames until the text `label` shows.
fn until_shown<S>(h: &mut Harness<'_, S>, label: &str) {
    until(h, label, |h| h.query_all_by_label_contains(label).next().is_some());
}

/// Clicks the one button named `label` and lets what it asked for end.
fn click<S>(h: &mut Harness<'_, S>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(6);
}

#[test]
fn settings_gain_mute_and_probe_asked_in_the_panel_reach_the_card() {
    let bench = Bench::new(turned_down());
    let mut h = bench.panel();
    until_shown(&mut h, "Set to 0 dB");
    h.get_by_label("Format").click();
    h.run_steps(6);
    click(&mut h, &sw_audio_in::words::format(&AT_96K));
    until_shown(&mut h, "Format set");
    assert_eq!(bench.card().format, Some(AT_96K), "the card asks for the format picked");
    until(&mut h, "the panel follows", |h| h.state().format_set() == Some(AT_96K));

    click(&mut h, "Set to 0 dB");
    until_shown(&mut h, "Device gain set");
    let volume = bench.card().state.volume.expect("a gain stage");
    assert_eq!(volume.master, db(0.0), "the device passes the samples as they are");
    until(&mut h, "gain read again", |h| {
        h.get_by_role_and_label(Role::Button, "Set to 0 dB").accesskit_node().is_disabled()
    });

    click(&mut h, "Mute");
    until_shown(&mut h, "Device mute set");
    assert_eq!(bench.card().state.mute, Some(true), "the device is muted");
    until_shown(&mut h, "Unmute");
    click(&mut h, "Unmute");
    until(&mut h, "unmuted", |_| bench.card().state.mute == Some(false));

    click(&mut h, "Probe again");
    until_shown(&mut h, "Probed: 6 formats taken of");
    let probed = bench.card().probed.expect("the card keeps its probe");
    assert!(probed.count.get() >= 2, "probed at the open and when asked: {probed:?}");
}

#[test]
fn record_and_stop_in_the_panel_record_the_card_and_show_its_readings() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    bench.act(Act::Format(Some(AT_96K)));
    let mut h = bench.panel();
    until(&mut h, "Record is on", |h| {
        h.query_by_role_and_label(Role::Button, "Record")
            .is_some_and(|record| !record.accesskit_node().is_disabled())
    });
    click(&mut h, "Record");
    until(&mut h, "recording", |h| h.state().phase() == sw_audio_in::Phase::Recording);
    until_shown(&mut h, "Levels, dBFS");
    assert!(
        h.get_by_role_and_label(Role::Button, "Probe again").accesskit_node().is_disabled(),
        "a probe waits for the stop"
    );

    click(&mut h, "Stop");
    until_shown(&mut h, "Stopped: the take is closed");
    until_shown(&mut h, "Last recording");
    assert_eq!(h.state().phase(), sw_audio_in::Phase::Idle, "a stop asked is no fault");
}

#[test]
fn record_is_off_while_the_card_is_held_and_denied() {
    let bench = Bench::new(blocked());
    bench.act(Act::Format(Some(AT_96K)));
    let mut h = bench.panel();
    until_shown(&mut h, "Notices (2)");
    assert_eq!(h.state().phase(), sw_audio_in::Phase::Blocked);
    assert!(
        h.get_by_role_and_label(Role::Button, "Record").accesskit_node().is_disabled(),
        "held and denied keep it from starting"
    );
}

#[test]
fn a_label_typed_in_the_header_is_kept_by_the_hub() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut h = bench.panel();
    until(&mut h, "the label's field is on", |h| {
        h.query_by_label("Label of audio0").is_some_and(|field| !field.accesskit_node().is_disabled())
    });

    h.get_by_label("Label of audio0").click();
    h.run_steps(2);
    h.get_by_label("Label of audio0").type_text("bench mic");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    until_shown(&mut h, "Label set");

    let place = block_on(sw_audio_in::place::place(bench.api.clone(), ROLE.to_owned())).expect("reads");
    assert_eq!(place.bound(None).and_then(|listed| listed.label.as_deref()), Some("bench mic"));
}

#[test]
fn the_role_moves_to_the_endpoint_picked_in_the_panel() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut h = bench.panel();
    until(&mut h, "the bind button is on", |h| {
        let button = h.query_by_role_and_label(Role::Button, "Bind to another endpoint…");
        button.is_some_and(|button| !button.accesskit_node().is_disabled())
    });

    click(&mut h, "Bind to another endpoint…");
    h.get_by_label_contains("IN 2 · ").click();
    until_shown(&mut h, "Bound: the role records this endpoint now");

    assert_eq!(bench.card().probe.endpoint.name, "IN 2");
    until(&mut h, "the panel shows it", |h| h.state().endpoint_name().as_deref() == Some("IN 2"));
}
