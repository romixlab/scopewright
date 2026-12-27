//! `firmware` through the gate: devices leave the session while they are updated and come back, the first failure stops
//! the rest, one in use is refused unless `anyway`, and an agent's update asks the person each time (DEV-4).

use crate::Bench;
use crate::hub::{key, plug, role};
use crate::record::{record, sources};
use std::sync::Arc;
use std::time::Duration;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{AnswerOwned, KeepsOwned};
use sw_capture_api::{RecordOntoOwned, RecordSpecOwned};
use sw_devices_api::{DeviceState, Hub as _};
use sw_dfu::{FakeUpdater, Script, Step};
use sw_firmware_api::{
    Firmware as _, FirmwareErrorOwned, FirmwareStatusOwned, FlashLeft, LatestFirmwareOwned, UPDATE_DEVICES_MAX, UpdateId, UpdateStageOwned,
    UpdateStep,
};
use sw_mock_portwright::MockPortwright;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The release of the fake updater.
const LATEST: &str = "0.25.0";
/// Why a write breaks.
const PULLED: &str = "The USB cable was pulled.";
/// How often a test looks at the session before it gives up.
const LOOKS_MAX: usize = 1_000;

type Roles = MaxLen<Vec<sw_api_types::RoleOwned>, UPDATE_DEVICES_MAX>;
type Began = Result<UpdateId, CallError<FirmwareErrorOwned>>;

fn roles(names: &[&str]) -> Roles {
    MaxLen::new(names.iter().map(|name| role(name)).collect()).expect("few roles")
}

fn version(text: &str) -> MaxLen<String, { sw_firmware_api::VERSION_MAX }> {
    MaxLen::new(text.to_owned()).expect("short")
}

/// A bench with an updater that knows the latest release, and a dongle of each of `serials` connected under the role
/// of the same letters in lower case.
async fn updatable(serials: &[&str]) -> (Bench, Arc<FakeUpdater>) {
    let bench = Bench::new();
    let updater = Arc::new(FakeUpdater::default());
    bench.commands.use_firmware_updater(updater.clone());
    for serial in serials {
        let (found, _) = plug(&bench, serial);
        connect(&bench, &found, &serial.to_lowercase()).await;
    }
    bench.served.firmware().check(&Bench::person()).await.expect("it is looked up");
    until(&bench, "the release", |status| matches!(status.latest, LatestFirmwareOwned::Found(_))).await;
    (bench, updater)
}

/// Connects the device of `found` under `name`.
async fn connect(bench: &Bench, found: &str, name: &str) {
    let (hub, cx) = (bench.served.hub(), Bench::person());
    hub.bind(&cx, role(name), key(found)).await.expect("a found device");
    hub.connect(&cx, role(name)).await.expect("bound");
}

async fn status(bench: &Bench) -> FirmwareStatusOwned {
    bench.served.firmware().status(&Bench::person()).await.expect("always readable")
}

/// The status once `holds` is true of it.
async fn until(bench: &Bench, what: &str, holds: impl Fn(&FirmwareStatusOwned) -> bool) -> FirmwareStatusOwned {
    for _ in 0..LOOKS_MAX {
        let status = status(bench).await;
        if holds(&status) {
            return status;
        }
        // the clock of the test moves on by itself
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("waited for {what}: {:?}", status(bench).await);
}

async fn update(bench: &Bench, cx: CallContext, names: &[&str], anyway: bool) -> Began {
    bench.served.firmware().update(&cx, roles(names), version(LATEST), anyway).await
}

/// Updates the devices of `names`, whatever they do, and waits for the end; their stages.
async fn updated(bench: &Bench, names: &[&str]) -> Vec<UpdateStageOwned> {
    update(bench, Bench::person(), names, true).await.expect("it begins");
    let status = until(bench, "the end", |status| !status.is_updating).await;
    status.updates.iter().map(|update| update.stage.clone()).collect()
}

/// How the hub's device of `serial` stands.
async fn state(bench: &Bench, serial: &str) -> DeviceState {
    let devices = bench.served.hub().devices(&Bench::person()).await.expect("the hub runs").into_inner();
    devices.iter().find(|device| device.serial.as_str() == serial).expect("it is listed").state
}

fn is_done(stage: &UpdateStageOwned) -> bool {
    matches!(stage, UpdateStageOwned::Done { version } if version.as_str() == LATEST)
}

fn refused(began: Began) -> FirmwareErrorOwned {
    match began {
        Err(CallError::Api(error)) => error,
        other => panic!("the area refuses it: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn without_an_updater_only_the_status_answers() {
    let bench = Bench::new();
    assert!(status(&bench).await.cannot.is_some(), "it says why");
    let check = bench.served.firmware().check(&Bench::person()).await;
    assert!(matches!(check, Err(CallError::Unavailable(_))), "{check:?}");
    let began = update(&bench, Bench::person(), &["pw0"], true).await;
    assert!(matches!(began, Err(CallError::Unavailable(_))), "{began:?}");
}

#[tokio::test(start_paused = true)]
async fn a_device_leaves_the_session_while_it_is_written_and_comes_back() {
    let (bench, updater) = updatable(&["A", "B"]).await;
    updater.play(Script::HoldsAt(Step::Write));
    let id = update(&bench, Bench::person(), &["a", "b"], true).await.expect("it begins");
    let writes = |stage: &UpdateStageOwned| matches!(stage, UpdateStageOwned::At { step: UpdateStep::Write, .. });
    let status = until(&bench, "the write", |status| writes(&status.updates[0].stage)).await;
    assert_eq!((status.is_updating, status.last), (true, Some(id)));
    assert_eq!(status.updates[1].stage, UpdateStageOwned::Waiting, "one after another");
    assert_eq!(state(&bench, "A").await, DeviceState::Present);
    assert_eq!(state(&bench, "B").await, DeviceState::Open, "its turn has not come");
    let opened = bench.served.hub().connect(&Bench::person(), role("a")).await;
    assert!(opened.is_err(), "nothing else talks to it: {opened:?}");
    assert_eq!(refused(update(&bench, Bench::person(), &["b"], true).await), FirmwareErrorOwned::Updating);

    updater.play(Script::Works);
    let status = until(&bench, "the end", |status| !status.is_updating).await;
    assert!(status.updates.iter().all(|update| is_done(&update.stage)), "{status:?}");
    assert_eq!(updater.asked(), ["A", "B"]);
    for serial in ["A", "B"] {
        assert_eq!(state(&bench, serial).await, DeviceState::Open, "{serial} is connected again");
    }
}

#[tokio::test(start_paused = true)]
async fn the_first_failure_stops_the_rest_and_is_finished_later() {
    let (bench, updater) = updatable(&["A", "B", "C"]).await;
    updater.play_for("B", Script::FailsAt(Step::Write, PULLED));
    let stages = updated(&bench, &["a", "b", "c"]).await;
    let [
        first,
        UpdateStageOwned::Failed { step, flash, why, next },
        UpdateStageOwned::NotStarted,
    ] = stages.as_slice()
    else {
        panic!("done, failed, not started: {stages:?}")
    };
    assert!(is_done(first), "{first:?}");
    assert_eq!((*step, *flash, why.as_str()), (UpdateStep::Write, FlashLeft::Partial, PULLED));
    assert!(next.contains("try again"), "{next:?}");
    assert_eq!(updater.asked(), ["A", "B"]);
    assert_eq!(state(&bench, "B").await, DeviceState::Present, "it waits in its bootloader");
    assert_eq!(state(&bench, "C").await, DeviceState::Open, "nobody touched it");

    updater.play_for("B", Script::Works);
    let stages = updated(&bench, &["b"]).await;
    assert!(stages.iter().all(is_done), "{stages:?}");
    assert_eq!(state(&bench, "B").await, DeviceState::Open);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_kept_its_firmware_is_connected_again() {
    let (bench, updater) = updatable(&["A"]).await;
    updater.play(Script::FailsAt(Step::Check, "The signature of the image is wrong."));
    let stages = updated(&bench, &["a"]).await;
    let untouched = |stage: &UpdateStageOwned| matches!(stage, UpdateStageOwned::Failed { flash: FlashLeft::Untouched, .. });
    assert!(stages.iter().all(untouched), "{stages:?}");
    assert_eq!(state(&bench, "A").await, DeviceState::Open);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_recorded_is_updated_only_anyway() {
    let (bench, updater) = updatable(&["A"]).await;
    let spec = RecordSpecOwned {
        sources: Some(sources("a", &["console[0].received"])),
        onto: RecordOntoOwned::Gathering,
    };
    record(&bench, spec).await.expect("a tape");
    let FirmwareErrorOwned::InUse { role: of, what } = refused(update(&bench, Bench::person(), &["a"], false).await) else {
        panic!("it is in use")
    };
    assert_eq!(of, role("a"));
    assert!(what.contains("is recorded"), "{what:?}");
    assert!(updater.asked().is_empty(), "nothing was written");
    assert!(updated(&bench, &["a"]).await.iter().all(is_done));
}

#[tokio::test(start_paused = true)]
async fn a_wrong_call_updates_nothing() {
    let (bench, updater) = updatable(&["A"]).await;
    let person = Bench::person();
    assert_eq!(refused(update(&bench, person, &[], true).await), FirmwareErrorOwned::BadRoles);
    assert_eq!(refused(update(&bench, person, &["a", "a"], true).await), FirmwareErrorOwned::BadRoles);
    let nobody = refused(update(&bench, person, &["a", "z"], true).await);
    assert_eq!(nobody, FirmwareErrorOwned::NotConnected { role: role("z") });
    let older = bench.served.firmware().update(&person, roles(&["a"]), version("0.24.0"), true).await;
    assert_eq!(refused(older), FirmwareErrorOwned::NotLatest);
    assert!(updater.asked().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_agents_update_asks_the_person_each_time() {
    let (bench, updater) = updatable(&["A"]).await;
    for answer in [
        AnswerOwned::Once,
        AnswerOwned::Refuse { why: MaxLen::new("not now".to_owned()).expect("short") },
    ] {
        let is_yes = answer == AnswerOwned::Once;
        let served = bench.served.clone();
        let call = tokio::spawn(async move { served.firmware().update(&Bench::agent(), roles(&["a"]), version(LATEST), true).await });
        let question = bench.pending().await.remove(0);
        assert_eq!(question.path.as_str(), "firmware.update");
        assert!(matches!(question.keeps, KeepsOwned::Not { .. }), "a yes is never kept: {:?}", question.keeps);
        assert!(question.says.starts_with("wants to write firmware 0.25.0 to a."), "{:?}", question.says);
        let asked = updater.asked().len();
        bench
            .served
            .actors()
            .answer(&Bench::person(), question.id, answer)
            .await
            .expect("the person answers");
        let began = call.await.expect("the task ends");
        assert_eq!(began.is_ok(), is_yes, "{began:?}");
        until(&bench, "the end", |status| !status.is_updating).await;
        assert_eq!(updater.asked().len() - asked, usize::from(is_yes));
    }
}

/// On the real clock: the mock answers from a thread of its own.
#[tokio::test]
async fn a_dongle_that_powers_its_plug_says_so() {
    let bench = Bench::new();
    let mock = MockPortwright::start();
    mock.with(|state| state.plug_vbus = portwright_api::VbusState::On);
    let found = bench.hub.plug("portwright", "M", mock.api());
    connect(&bench, &found, "m").await;
    let uses = bench.served.firmware().uses(&Bench::person(), roles(&["m"])).await.expect("readable").into_inner();
    let [used] = uses.as_slice() else { panic!("one device: {uses:?}") };
    assert!(used.untold.is_none(), "{used:?}");
    assert!(used.drives.iter().any(|drive| drive.as_str() == "plug VBUS"), "{used:?}");

    mock.answer("gpio[1].pin[0].mode", &ww_gpio::Mode::PushPullOutput);
    let uses = bench.served.firmware().uses(&Bench::person(), roles(&["m"])).await.expect("readable");
    assert!(uses[0].drives.iter().any(|drive| drive.as_str() == "1 GPIO pin"), "{uses:?}");

    // the plug's own time ran out: off as well
    mock.with(|state| state.plug_vbus = portwright_api::VbusState::TimeUp);
    let uses = bench.served.firmware().uses(&Bench::person(), roles(&["m"])).await.expect("readable");
    assert!(uses[0].drives.iter().all(|drive| drive.as_str() != "plug VBUS"), "{uses:?}");

    mock.with(|state| state.plug_vbus = portwright_api::VbusState::Off);
    let uses = bench.served.firmware().uses(&Bench::person(), roles(&["m"])).await.expect("readable");
    assert!(uses[0].drives.iter().all(|drive| drive.as_str() != "plug VBUS"), "{uses:?}");
}
