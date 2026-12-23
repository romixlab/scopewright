//! The Firmware panel on the mock dongle, with a fake updater in place of the real one.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use std::future::{pending, poll_fn};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};
use sw_dfu::{Cause, FirmwareUpdater, Linked, Release, VersionOwned};
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};
use wire_weaver::call::{BoxFuture, Source};
use ww_api::prelude::MaxLen;
use ww_dfu::{BootTarget, Error as DfuError};
use ww_firmware_info::{BuildProfileOwned, Bytes, FirmwareSummaryOwned};

/// What the panel asks before the restart.
const QUESTION: &str = "Send this to portwright0?";
const SIZE: Bytes<u32> = Bytes::new(214 * 1024);
const PART: Bytes<u32> = Bytes::new(90 * 1024);

/// What the fake updater does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Works,
    Offline,
    SumDiffers,
    StopsWriting,
    BreaksWriting,
    /// The dongle is not back until the script is [Script::Works].
    WaitsForBack,
}

static SCRIPT: Mutex<Script> = Mutex::new(Script::Works);
static WAITING: Mutex<Option<Waker>> = Mutex::new(None);
/// The app links one updater, so one test at a time has it.
static TURN: Mutex<()> = Mutex::new(());

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Follows `script` from now on.
fn play(script: Script) {
    *locked(&SCRIPT) = script;
    let waiting = locked(&WAITING).take();
    if let Some(waker) = waiting {
        waker.wake();
    }
}

fn is(script: Script) -> bool {
    *locked(&SCRIPT) == script
}

struct FakeUpdater;

static FAKE: FakeUpdater = FakeUpdater;

inventory::submit! { Linked(&FAKE) }

impl FirmwareUpdater for FakeUpdater {
    fn latest(&self) -> BoxFuture<'_, Result<Release, Source>> {
        Box::pin(async {
            if is(Script::Offline) {
                return Err(Source::from("GitHub did not answer."));
            }
            Ok(Release {
                version: VersionOwned::new(0, 25, 0),
                published: "9 Dec 2026".to_owned(),
                notes: vec!["The meter keeps its window.".to_owned()],
                takes: None,
            })
        })
    }

    fn check<'a>(&'a self, _role: &'a str, _release: &'a Release) -> BoxFuture<'a, Result<Bytes<u32>, Cause>> {
        Box::pin(async { if is(Script::SumDiffers) { Err(Cause::SumDiffers) } else { Ok(SIZE) } })
    }

    fn restarted<'a>(&'a self, _role: &'a str) -> BoxFuture<'a, Result<(), Cause>> {
        Box::pin(async { Ok(()) })
    }

    fn write<'a>(
        &'a self,
        _role: &'a str,
        _release: &'a Release,
        written: &'a (dyn Fn(Bytes<u32>) + Send + Sync),
    ) -> BoxFuture<'a, Result<(), Cause>> {
        Box::pin(async move {
            written(PART);
            if is(Script::StopsWriting) {
                pending::<()>().await;
            }
            if is(Script::BreaksWriting) {
                return Err(Cause::Updater("The bootloader stopped answering.".into()));
            }
            written(SIZE);
            Ok(())
        })
    }

    fn back<'a>(&'a self, _role: &'a str) -> BoxFuture<'a, Result<VersionOwned, Cause>> {
        Box::pin(poll_fn(|cx| {
            // the waker first: a script that changes in between still wakes it
            *locked(&WAITING) = Some(cx.waker().clone());
            if is(Script::WaitsForBack) {
                Poll::Pending
            } else {
                Poll::Ready(Ok(VersionOwned::new(0, 25, 0)))
            }
        }))
    }
}

/// The panel on a dongle that runs 0.`minor`.0, with the updater following `script`.
fn open(bench: &Bench, minor: u32, script: Script) -> Harness<'static, Opened> {
    play(script);
    bench.mock.with(move |state| state.firmware_version = [0, minor, 0]);
    let mut h = bench.open("device-firmware", "device.dfu", vec2(420.0, 400.0));
    until(&mut h, "the running version", |h| shows(h, &format!("runs: 0.{minor}.0")));
    h
}

/// Opens the panel on 0.24.0 and clicks Update.
fn update(bench: &Bench, script: Script) -> Harness<'static, Opened> {
    let mut h = open(bench, 24, script);
    until(&mut h, "the latest release", |h| shows(h, "latest: 0.25.0 9 Dec 2026"));
    h.get_by_label("Update").click();
    h
}

/// Says yes to the restart, which the panel asks about.
fn say_yes(h: &mut Harness<'_, Opened>) {
    until(h, "the question", |h| shows(h, QUESTION));
    h.get_by_label("Send it").click();
}

/// Whether a value says that it is the last one of a dongle that left.
fn is_grey(h: &Harness<'_, Opened>) -> bool {
    let all = h.query_all(By::new().predicate(|_| true));
    all.filter_map(|node| node.accesskit_node().description())
        .any(|why| why.contains("this is its last value"))
}

fn reboots(bench: &Bench) -> Vec<BootTarget> {
    bench.mock.with(|state| state.reboots.clone())
}

#[test]
fn it_shows_the_running_version_and_the_latest() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    let mut h = open(&bench, 24, Script::Works);
    until(&mut h, "the latest release", |h| shows(h, "latest: 0.25.0 9 Dec 2026"));
    assert!(shows(&h, "what is new"));
    h.snapshot_options("firmware", &snapshot_options());
}

#[test]
fn the_latest_release_leaves_nothing_to_do() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    let mut h = open(&bench, 25, Script::Works);
    until(&mut h, "the comparison", |h| shows(h, "nothing to do"));
    assert!(!shows(&h, "Update steps"));
}

#[test]
fn an_update_is_done_when_the_dongle_says_so() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    let mut h = update(&bench, Script::WaitsForBack);
    say_yes(&mut h);
    until(&mut h, "the last step", |h| shows(h, "Update steps: back, 3 of 4 done"));
    assert_eq!(reboots(&bench), [BootTarget::Updater]);
    assert!(shows(&h, "runs: 0.24.0"));
    assert!(!shows(&h, "It runs 0.25.0."));

    let new = FirmwareSummaryOwned {
        name: MaxLen::new("portwright".to_owned()).expect("a short name"),
        version: VersionOwned::new(0, 25, 0),
        git: None,
        built: None,
        profile: BuildProfileOwned::Release,
    };
    bench.mock.answer("device.firmware.FIRMWARE", &new);
    play(Script::Works);
    until(&mut h, "the new version", |h| shows(h, "runs: 0.25.0"));
    assert!(shows(&h, "It runs 0.25.0."));
    assert!(shows(&h, "nothing to do"));
}

#[test]
fn the_write_goes_on_while_the_dongle_is_away() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    let mut h = update(&bench, Script::StopsWriting);
    say_yes(&mut h);
    until(&mut h, "the bytes", |h| shows(h, "90 of 214 KiB"));
    assert!(shows(&h, "Update: 42 %"));
    bench.unplug();
    until(&mut h, "the dongle to be gone", is_grey);
    assert!(shows(&h, "Update: 42 %"));
    assert!(shows(&h, "Plug VBUS is off until the dongle is back."));
}

#[test]
fn a_broken_write_is_finished_from_the_panel() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    let mut h = update(&bench, Script::BreaksWriting);
    say_yes(&mut h);
    until(&mut h, "the failure", |h| shows(h, "Update steps: failed, 2 of 4 done"));
    bench.unplug();
    until(&mut h, "the dongle to be gone", is_grey);
    until(&mut h, "what is left", |h| shows(h, "The image is not whole."));

    // a second try that fails before the write still leaves half an image
    play(Script::SumDiffers);
    h.get_by_label("Try again").click();
    until(&mut h, "the sum", |h| shows(h, "Update steps: differs, 0 of 4 done"));
    assert!(shows(&h, "The image is not whole."));

    play(Script::Works);
    h.get_by_label("Try again").click();
    until(&mut h, "the end", |h| shows(h, "It runs 0.25.0."));
    assert_eq!(reboots(&bench), [BootTarget::Updater], "a dongle in its bootloader is asked nothing");
}

#[test]
fn a_dongle_that_leaves_before_the_answer_ends_the_update() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    let mut h = update(&bench, Script::Works);
    until(&mut h, "the question", |h| shows(h, QUESTION));
    bench.unplug();
    until(&mut h, "the end", |h| shows(h, "Not sent: the device left before the answer."));
    assert!(!shows(&h, "Update: restarting"));
    assert!(reboots(&bench).is_empty());
}

#[test]
fn an_image_with_another_sum_is_not_written() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    let mut h = update(&bench, Script::SumDiffers);
    until(&mut h, "the failure", |h| shows(h, "Nothing was written. The sum of the image differs."));
    assert!(shows(&h, "Update steps: differs, 0 of 4 done"));
    assert!(shows(&h, "Try again"));
    assert!(reboots(&bench).is_empty());
}

#[test]
fn a_refused_restart_shows_the_reason() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    bench.mock.answer("device.boot.reboot", &Err::<(), _>(DfuError::Busy));
    let mut h = update(&bench, Script::Works);
    say_yes(&mut h);
    until(&mut h, "the refusal", |h| {
        shows(h, "Nothing was written. Another update of this device is under way.")
    });
    assert!(shows(&h, "runs: 0.24.0"));
}

#[test]
fn a_no_to_the_restart_leaves_the_update_to_be_started() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    let mut h = update(&bench, Script::Works);
    until(&mut h, "the question", |h| shows(h, QUESTION));
    assert!(shows(&h, "Nothing is written yet."));
    assert!(!shows(&h, "Plug VBUS is off until the dongle is back."));

    h.get_by_label("Cancel").click();
    until(&mut h, "the no", |h| shows(h, "Not sent: cancelled in the panel."));
    assert!(reboots(&bench).is_empty());
    assert!(!shows(&h, "Update steps: refused"), "a no is no trouble");
    assert!(!shows(&h, "Try again"));
}

#[test]
fn a_release_that_could_not_be_looked_up_is_asked_again() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    let mut h = open(&bench, 24, Script::Offline);
    until(&mut h, "the reason", |h| shows(h, "GitHub did not answer."));
    play(Script::Works);
    h.get_by_label("Check again").click();
    until(&mut h, "the latest release", |h| shows(h, "latest: 0.25.0"));
}

#[test]
fn it_keeps_the_version_of_a_dongle_that_left() {
    let _turn = locked(&TURN);
    let bench = Bench::start();
    let mut h = open(&bench, 24, Script::Works);
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "runs: 0.24.0"));
    bench.plug();
    until(&mut h, "the dongle to be back", |h| !shows(h, "Not connected."));
}
