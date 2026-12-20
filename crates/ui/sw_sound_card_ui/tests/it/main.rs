//! The sound card view, headless through `egui_kittest`, over the real command API behind its gate and eventfull's
//! fake UMC202HD listed beside a hub in memory: what the card says shows with its tone, and the format and the setup
//! the person picks and types reach the card.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::{
    Consent, Container, FakeEndpoint, FakeInput, Format, InputKind, SessionOwned, SessionState, SetupOwned, UMC202HD_ID,
};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned};
use sw_api::sw_devices_api::Hub as _;
use sw_commands::{Clock as _, Commands, SystemClock, Threads};
use sw_devices::{FakeHub, SOUND_KEY_PREFIX, SoundPort};
use sw_sound_card_ui::SoundCardPanel;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use wire_weaver::ww_api::mount::MountNameOwned;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen};

/// The role the card is bound to.
const ROLE: &str = "mic0";

/// The item id of `AudioInputApi`'s setup.
const SETUP: u32 = 6;

/// What the UMC202HD delivers at 192 kHz.
const AT_192K: Format = Format::int(192_000, 2, Container::bounded(32), 24).with_mask(0x3);

/// A session of the person with the fake card `endpoint` under [ROLE] when `connected`, its library in a scratch
/// folder.
struct Bench {
    api: sw_api::Caller,
    _root: tempfile::TempDir,
}

impl Bench {
    fn new(endpoint: FakeEndpoint, connected: bool) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        let root = tempfile::tempdir().expect("a scratch folder");
        commands.use_folders(sw_paths::Folders::under(root.path().to_owned()));
        let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(FakeInput::new(endpoint)));
        commands.use_hub(Arc::new(port));
        let api = commands.caller();
        if connected {
            let (cx, role) = (CallContext::local(), RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short")));
            let key = DeviceKeyOwned(MaxLen::new(format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")).expect("short"));
            block_on(api.hub().bind(&cx, role.clone(), key)).expect("the card is found");
            block_on(api.hub().connect(&cx, role)).expect("bound");
        }
        Self { api, _root: root }
    }

    /// The view of the card, settled; its calls run on a manual runtime, settled at the start of each frame.
    fn view(&self) -> Harness<'static, SoundCardPanel> {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let panel = SoundCardPanel::new(self.api.clone().promises(runtime), ROLE.to_owned());
        let mut h = sw_ui_testkit::settled(vec2(900.0, 320.0), manual, SoundCardPanel::ui, panel);
        ve_theme::setup(&h.ctx);
        h.run_steps(6);
        h
    }

    /// The setup the card keeps, read through the gate as an agent would.
    fn setup(&self) -> SetupOwned {
        let cx = CallContext::local();
        let name = MountNameOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
        let index = block_on(self.api.devices_index_of(&cx, name)).expect("readable").expect("mounted");
        let slot = block_on(self.api.devices(&cx, index)).expect("mounted");
        let bytes = block_on(slot.read(&cx, &[SETUP])).expect("readable");
        SetupOwned::from_ww_bytes_owned(&bytes).expect("decodes")
    }
}

/// Most frames a test waits for a condition: far more than a request through the session's threads takes.
const STEPS_MAX: usize = 10_000;

/// Runs frames until the text `label` shows.
fn until_shown(h: &mut Harness<'_, SoundCardPanel>, label: &str) {
    for _ in 0..STEPS_MAX {
        if h.query_by_label_contains(label).is_some() {
            return;
        }
        h.step();
    }
    panic!("{label}: not shown within {STEPS_MAX} frames");
}

/// Clicks the one control named `label` and lets what it asked for end.
fn click(h: &mut Harness<'_, SoundCardPanel>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(6);
}

/// Opens the combo box `combo` and picks its option `option`.
fn pick(h: &mut Harness<'_, SoundCardPanel>, combo: &str, option: &str) {
    click(h, combo);
    click(h, option);
}

#[test]
fn what_scales_mutes_or_holds_the_card_shows_before_it_records() {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.state.mute = Some(true);
    endpoint.state.sessions = vec![SessionOwned {
        process: 4242,
        name: "Recorder".to_owned(),
        state: SessionState::Active,
    }];
    endpoint.held = true;
    endpoint.state.consent = Consent::Denied;
    let bench = Bench::new(endpoint, true);
    let mut h = bench.view();
    until_shown(&mut h, "The device is muted");
    until_shown(&mut h, "Recorder (process 4242)");
    until_shown(&mut h, "The privacy setting denies desktop programs the microphone");
    h.snapshot_options("sound_card_notices", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_format_and_setup_set_in_the_view_reach_the_card() {
    let bench = Bench::new(FakeEndpoint::umc202hd(), true);
    let mut h = bench.view();
    until_shown(&mut h, "No notices");
    assert!(h.get_by_label("Save setup").accesskit_node().is_disabled(), "nothing changed yet");
    pick(&mut h, "Format", &AT_192K.to_string());
    click(&mut h, "Set format");
    until_shown(&mut h, "Format set: 192000 Hz");
    assert_eq!(h.state().format_set(), Some(AT_192K));

    pick(&mut h, "Input of channel 1", "line");
    pick(&mut h, "+48 V of channel 2", "on");
    h.get_by_label("Note of channel 2").focus();
    h.run_steps(2);
    h.get_by_label("Note of channel 2").type_text("condenser on the bench");
    h.run_steps(2);
    h.snapshot_options("sound_card_setup", &sw_ui_testkit::snapshot_options());
    click(&mut h, "Save setup");
    until_shown(&mut h, "Setup saved");
    let setup = bench.setup();
    assert_eq!(setup.channels[0].input, InputKind::Line);
    assert_eq!(setup.channels[1].phantom, Some(true));
    assert_eq!(setup.channels[1].note, "condenser on the bench");
}

#[test]
fn without_a_card_the_view_says_so() {
    let bench = Bench::new(FakeEndpoint::umc202hd(), false);
    let mut h = bench.view();
    until_shown(&mut h, "No sound card connected.");
}
