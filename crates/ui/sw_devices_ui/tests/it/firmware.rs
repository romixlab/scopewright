//! The Firmware panel on the mock dongle, with a fake updater in place of the real one.

use egui::{Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use std::ops::Deref;
use std::sync::Arc;
use sw_api::sw_api_types::RoleOwned;
use sw_devices::FakeHub;
use sw_dfu::{FakeUpdater, Script, Step, VersionOwned};
use sw_panel_testkit::{Opened, ROLE, shows, snapshot_options, until};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_firmware_info::{BuildProfileOwned, FirmwareSummaryOwned};

/// What the panel asks before the update.
const QUESTION: &str = "Send this to portwright0?";
/// Why a write breaks.
const STOPPED: &str = "The bootloader stopped answering.";
const SERIAL: &str = "A000";
const WINDOW: Vec2 = vec2(420.0, 400.0);

/// A session whose mock dongle comes from a hub, as an update needs it, and what updates it.
struct Bench {
    bench: sw_panel_testkit::Bench,
    hub: Arc<FakeHub>,
    updater: Arc<FakeUpdater>,
}

impl Deref for Bench {
    type Target = sw_panel_testkit::Bench;

    fn deref(&self) -> &Self::Target {
        &self.bench
    }
}

impl Bench {
    fn start() -> Self {
        let bench = sw_panel_testkit::Bench::start();
        bench.unplug();
        let (hub, updater) = (Arc::new(FakeHub::new()), Arc::new(FakeUpdater::default()));
        bench.commands.use_hub(hub.clone());
        bench.commands.use_firmware_updater(updater.clone());
        let bench = Self { bench, hub, updater };
        bench.connect();
        bench
    }

    /// Plugs the dongle in and connects it under its role.
    fn connect(&self) {
        let key = self.hub.plug("portwright", SERIAL, self.mock.api());
        let (api, cx) = (self.commands.caller(), CallContext::local());
        let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("a short role"));
        futures_lite::future::block_on(async {
            let devices = api.hub().devices(&cx).await.expect("the hub lists its devices").into_inner();
            let device = devices.into_iter().find(|device| device.key.0.as_str() == key).expect("it is plugged in");
            api.hub().bind(&cx, role.clone(), device.key).await.expect("the role is free");
            api.hub().connect(&cx, role).await.expect("the hub has the device");
        });
    }

    /// Takes the dongle off USB.
    fn pull(&self) {
        self.hub.unplug(&format!("usb:1209:0001:{SERIAL}"));
    }

    /// The dongle runs 0.25.0 from now on.
    fn run_the_latest(&self) {
        let new = FirmwareSummaryOwned {
            name: MaxLen::new("portwright".to_owned()).expect("a short name"),
            version: VersionOwned::new(0, 25, 0),
            git: None,
            built: None,
            profile: BuildProfileOwned::Release,
        };
        self.mock.answer("device.firmware.FIRMWARE", &new);
    }
}

/// The panel on a dongle that runs 0.`minor`.0.
fn open(bench: &Bench, minor: u32) -> Harness<'static, Opened> {
    bench.mock.with(move |state| state.firmware_version = [0, minor, 0]);
    let mut h = bench.open("device-firmware", "device.dfu", WINDOW);
    until(&mut h, "the running version", |h| shows(h, &format!("runs: 0.{minor}.0")));
    h
}

/// Opens the panel on 0.24.0 and clicks Update; the updater follows `script`.
fn update(bench: &Bench, script: Script) -> Harness<'static, Opened> {
    bench.updater.play(script);
    let mut h = open(bench, 24);
    until(&mut h, "the latest release", |h| shows(h, "latest: 0.25.0 9 Dec 2026"));
    click(&mut h, "Update");
    h
}

/// Clicks the button `label` once it is in view: a new question scrolls there a frame after it shows.
fn click(h: &mut Harness<'_, Opened>, label: &str) {
    until(h, &format!("{label} in view"), |h| {
        let rect = h.query_by_label(label).map(|button| button.rect());
        rect.is_some_and(|rect| rect.top() >= 0.0 && rect.bottom() <= WINDOW.y)
    });
    h.get_by_label(label).click();
}

/// Says yes to the update, which the panel asks about.
fn say_yes(h: &mut Harness<'_, Opened>) {
    until(h, "the question", |h| shows(h, QUESTION));
    click(h, "Send it");
}

/// Whether a value says that it is the last one of a dongle that left.
fn is_grey(h: &Harness<'_, Opened>) -> bool {
    let all = h.query_all(By::new().predicate(|_| true));
    all.filter_map(|node| node.accesskit_node().description())
        .any(|why| why.contains("this is its last value"))
}

#[test]
fn it_shows_the_running_version_and_the_latest() {
    let bench = Bench::start();
    let mut h = open(&bench, 24);
    until(&mut h, "the latest release", |h| shows(h, "latest: 0.25.0 9 Dec 2026"));
    assert!(shows(&h, "what is new"));
    h.snapshot_options("firmware", &snapshot_options());
}

#[test]
fn the_latest_release_leaves_nothing_to_do() {
    let bench = Bench::start();
    let mut h = open(&bench, 25);
    until(&mut h, "the comparison", |h| shows(h, "nothing to do"));
    assert!(!shows(&h, "Update steps"));
}

#[test]
fn an_update_is_done_when_the_dongle_says_so() {
    let bench = Bench::start();
    let mut h = update(&bench, Script::HoldsAt(Step::Back));
    say_yes(&mut h);
    until(&mut h, "the last step", |h| shows(h, "Update steps: back, 3 of 4 done"));
    assert!(shows(&h, "runs: 0.24.0"));

    bench.run_the_latest();
    bench.updater.play(Script::Works);
    until(&mut h, "the new version", |h| shows(h, "runs: 0.25.0") && shows(h, "nothing to do"));
    assert_eq!(bench.updater.asked(), [SERIAL]);
}

#[test]
fn a_dongle_that_was_away_between_two_frames_shows_its_new_version() {
    let bench = Bench::start();
    let mut h = open(&bench, 24);
    bench.pull();
    bench.run_the_latest();
    bench.connect();
    until(&mut h, "the new version", |h| shows(h, "runs: 0.25.0"));
}

#[test]
fn the_write_goes_on_without_the_panel() {
    let bench = Bench::start();
    let mut h = update(&bench, Script::HoldsAt(Step::Write));
    say_yes(&mut h);
    until(&mut h, "the bytes", |h| shows(h, "90 of 214 KiB"));
    assert!(shows(&h, "Update: 42 %"));
    until(&mut h, "the dongle to be gone", is_grey);
    assert!(shows(&h, "Plug VBUS is off until the dongle is back."));

    drop(h);
    let mut h = bench.open("device-firmware", "device.dfu", WINDOW);
    until(&mut h, "the bytes in a new panel", |h| shows(h, "Update: 42 %"));
}

#[test]
fn a_broken_write_is_finished_from_the_panel() {
    let bench = Bench::start();
    let mut h = update(&bench, Script::FailsAt(Step::Write, STOPPED));
    say_yes(&mut h);
    until(&mut h, "the failure", |h| shows(h, "Update steps: failed, 2 of 4 done"));
    until(&mut h, "the dongle to be gone", is_grey);
    assert!(shows(&h, STOPPED));
    assert!(shows(&h, "the update goes on from the bootloader"), "it says what gets the dongle back");

    // a second try that fails before the write still leaves half an image; the question shows without a dongle
    bench.updater.play(Script::FailsAt(Step::Check, "GitHub did not answer."));
    until(&mut h, "another try", |h| shows(h, "Try again"));
    click(&mut h, "Try again");
    say_yes(&mut h);
    until(&mut h, "the check", |h| shows(h, "Update steps: failed, 0 of 4 done"));
    assert!(shows(&h, "the update goes on from the bootloader"));

    bench.run_the_latest();
    bench.updater.play(Script::Works);
    until(&mut h, "another try", |h| shows(h, "Try again"));
    click(&mut h, "Try again");
    say_yes(&mut h);
    until(&mut h, "the end", |h| shows(h, "runs: 0.25.0"));
}

#[test]
fn a_dongle_that_leaves_before_the_answer_ends_the_update() {
    let bench = Bench::start();
    let mut h = update(&bench, Script::Works);
    until(&mut h, "the question", |h| shows(h, QUESTION));
    bench.pull();
    until(&mut h, "the end", |h| shows(h, "Not sent: the device left before the answer."));
    assert!(bench.updater.asked().is_empty());
}

#[test]
fn a_refused_image_is_not_written() {
    let bench = Bench::start();
    let mut h = update(&bench, Script::FailsAt(Step::Check, "The signature of the image is wrong."));
    say_yes(&mut h);
    until(&mut h, "the failure", |h| shows(h, "The signature of the image is wrong."));
    assert!(shows(&h, "It keeps its old firmware."));
    assert!(shows(&h, "Update steps: failed, 0 of 4 done"));
    until(&mut h, "another try", |h| shows(h, "Try again"));
}

#[test]
fn a_no_leaves_the_update_to_be_started() {
    let bench = Bench::start();
    let mut h = update(&bench, Script::Works);
    until(&mut h, "the question", |h| shows(h, QUESTION));
    assert!(!shows(&h, "Plug VBUS is off until the dongle is back."));

    click(&mut h, "Cancel");
    until(&mut h, "the no", |h| shows(h, "Not sent: cancelled in the panel."));
    assert!(bench.updater.asked().is_empty());
    assert!(!shows(&h, "Try again"), "a no is no trouble");
}

#[test]
fn a_dongle_in_use_says_what_the_update_ends() {
    let bench = Bench::start();
    bench.mock.with(|state| state.plug_vbus = portwright_api::VbusState::On);
    let mut h = update(&bench, Script::Works);
    until(&mut h, "the question", |h| shows(h, QUESTION));
    assert!(shows(&h, "drives plug VBUS"));
    assert!(shows(&h, "Nothing is written yet."));
    click(&mut h, "Send it");
    until(&mut h, "the update", |_| bench.updater.asked() == [SERIAL]);
}

#[test]
fn a_release_that_could_not_be_looked_up_is_asked_again() {
    let bench = Bench::start();
    bench.updater.go_offline(Some("GitHub did not answer."));
    let mut h = open(&bench, 24);
    until(&mut h, "the reason", |h| shows(h, "GitHub did not answer."));
    bench.updater.go_offline(None);
    click(&mut h, "Check again");
    until(&mut h, "the latest release", |h| shows(h, "latest: 0.25.0"));
}

#[test]
fn without_an_updater_the_button_says_why() {
    let bench = sw_panel_testkit::Bench::start();
    let mut h = bench.open("device-firmware", "device.dfu", WINDOW);
    until(&mut h, "the reason", |h| shows(h, "This session has no part that updates firmware."));
    assert!(h.get_by_label("Update").accesskit_node().is_disabled());
}

#[test]
fn it_keeps_the_version_of_a_dongle_that_left() {
    let bench = Bench::start();
    let mut h = open(&bench, 24);
    bench.pull();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "runs: 0.24.0"));
    bench.connect();
    until(&mut h, "the dongle to be back", |h| !shows(h, "Not connected."));
}
