//! The hub through the gate: devices the fake hub finds, bound to roles, connected under them, blinked.

use crate::Bench;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api_types::{DeviceKeyOwned, LookupError, RoleOwned};
use sw_devices::MoveRefusal;
use sw_devices_api::{
    DeviceRoute, DeviceSourcesOwned, DeviceState, FirmwareMismatch, Hub as _, HubError, MoveErrorOwned, OlderSide, SerialPortsOwned,
    SoundCardsOwned, SpokenLayer, SpokenVersion,
};
use sw_fake_device::{FakePortwright, vbus_cycle_args, vbus_cycle_path};
use wire_weaver::call::{CallError, Error};
use wire_weaver::ww_api::mount::MountNameOwned;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

pub(crate) fn role(text: &str) -> RoleOwned {
    RoleOwned(MaxLen::new(text.to_owned()).expect("short"))
}

pub(crate) fn key(text: &str) -> DeviceKeyOwned {
    DeviceKeyOwned(MaxLen::new(text.to_owned()).expect("short"))
}

/// The area's own error a call answered with.
fn refused<T>(reply: Result<T, CallError<HubError>>) -> Option<HubError> {
    match reply {
        Err(CallError::Api(error)) => Some(error),
        _ => None,
    }
}

/// A Portwright of `serial` plugged into the bench's hub; its key.
pub(crate) fn plug(bench: &Bench, serial: &str) -> (String, Arc<FakePortwright>) {
    let device = Arc::new(FakePortwright::new());
    (bench.hub.plug("portwright", serial, device.clone()), device)
}

/// The person cycles VBUS of the device mounted under `name`.
async fn cycle(bench: &Bench, name: &str) -> Result<Vec<u8>, Error> {
    let cx = Bench::person();
    let index = bench
        .served
        .devices_index_of(&cx, MountNameOwned(MaxLen::new(name.to_owned()).expect("short")))
        .await;
    let slot = bench.served.devices(&cx, index.expect("readable").expect("a role once mounted")).await?;
    let args = vbus_cycle_args(Millis::new(100)).expect("the arguments serialize");
    slot.call(&cx, &vbus_cycle_path(), args).await
}

#[tokio::test(start_paused = true)]
async fn the_person_binds_a_role_and_connects_its_device() {
    let bench = Bench::new();
    let (b1, device) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    let devices = hub.devices(&cx).await.expect("the hub runs").into_inner();
    let [found] = devices.as_slice() else {
        panic!("one device: {devices:?}")
    };
    assert_eq!((found.key.0.as_str(), found.state), (b1.as_str(), DeviceState::Present));
    assert_eq!(found.role.as_ref().map(|r| r.0.as_str()), Some("portwright0"), "named as it arrived");

    hub.bind(&cx, role("portwright1"), key(&b1)).await.expect("a found device");
    hub.connect(&cx, role("portwright1")).await.expect("bound");
    let devices = hub.devices(&cx).await.expect("the hub runs").into_inner();
    assert_eq!(devices[0].state, DeviceState::Open);
    assert_eq!(devices[0].role.as_ref().map(|r| r.0.as_str()), Some("portwright1"));
    assert_eq!(devices[0].route, Some(DeviceRoute::Direct));
    assert_eq!(devices[0].firmware.as_ref().map(|f| f.as_str()), Some("portwright 0.1.0 (0a1b2c3)"));

    cycle(&bench, "portwright1").await.expect("the cycle runs");
    assert_eq!(device.cycles().len(), 1, "the call reached the device behind portwright1");

    hub.disconnect(&cx, role("portwright1")).await.expect("connected");
    assert_eq!(hub.devices(&cx).await.expect("the hub runs")[0].state, DeviceState::Present);
}

#[tokio::test(start_paused = true)]
async fn a_pinned_role_waits_for_its_own_device() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.bind(&cx, role("portwright0"), key(&b1)).await.expect("a found device");
    hub.pin(&cx, role("portwright0"), true).await.expect("bound");
    bench.hub.unplug(&b1);
    plug(&bench, "B2");
    let roles = hub.roles(&cx).await.expect("readable").into_inner();
    assert_eq!((roles[0].device.as_ref(), roles[0].pinned), (None, true), "B2 is not its device");
    assert_eq!(refused(hub.connect(&cx, role("portwright0")).await), Some(HubError::Unbound));

    plug(&bench, "B1");
    let roles = hub.roles(&cx).await.expect("readable").into_inner();
    assert_eq!(roles[0].device.as_ref().map(|k| k.0.as_str()), Some(b1.as_str()), "B1 came back");
}

/// Firmware one generation of the link behind this app.
const OLDER: FirmwareMismatch = FirmwareMismatch {
    layer: SpokenLayer::Link,
    firmware: SpokenVersion::Generation { number: 1 },
    app: SpokenVersion::Generation { number: 2 },
    older: OlderSide::Firmware,
};

/// What the row of the bench's one device says of its firmware.
async fn mismatch(bench: &Bench) -> Option<FirmwareMismatch> {
    bench.served.hub().devices(&Bench::person()).await.expect("the hub runs")[0].mismatch
}

#[tokio::test(start_paused = true)]
async fn firmware_of_another_version_is_told_until_it_is_updated() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.bind(&cx, role("dut"), key(&b1)).await.expect("a found device");
    bench.hub.set_mismatch(&b1, Some(OLDER));
    let typed = Some(HubError::Mismatch { mismatch: OLDER });
    assert_eq!(refused(hub.connect(&cx, role("dut")).await), typed);
    assert_eq!(mismatch(&bench).await, Some(OLDER));
    assert_eq!(refused(hub.identify(&cx, role("dut")).await), typed);
    assert_eq!(mismatch(&bench).await, Some(OLDER), "it stays, whatever is read or tried");

    bench.hub.set_mismatch(&b1, None);
    hub.connect(&cx, role("dut")).await.expect("the new firmware answers");
    assert_eq!(mismatch(&bench).await, None);
}

#[tokio::test(start_paused = true)]
async fn an_unplugged_device_may_come_back_with_other_firmware() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.bind(&cx, role("dut"), key(&b1)).await.expect("a found device");
    bench.hub.set_mismatch(&b1, Some(OLDER));
    hub.connect(&cx, role("dut")).await.expect_err("its firmware is older");
    bench.hub.unplug(&b1);
    assert_eq!(mismatch(&bench).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_label_shows_in_the_device_list() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    let label = Some(MaxLen::new("left bench".to_owned()).expect("short"));
    hub.label(&cx, key(&b1), label).await.expect("a found device");
    let devices = hub.devices(&cx).await.expect("the hub runs");
    assert_eq!(devices[0].label.as_ref().map(|l| l.as_str()), Some("left bench"));
    let unknown = hub.label(&cx, key("usb:1209:0001:none"), None).await;
    assert_eq!(refused(unknown), Some(HubError::UnknownDevice));
}

#[tokio::test(start_paused = true)]
async fn while_the_devices_cannot_be_read_the_roles_stand() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.bind(&cx, role("portwright0"), key(&b1)).await.expect("a found device");
    bench.hub.set_failing(true);
    hub.devices(&cx).await.expect_err("the devices cannot be read");
    assert_eq!(hub.roles(&cx).await.expect("the session's").len(), 1);
    hub.identify(&cx, role("portwright0")).await.expect_err("its device cannot be found");
}

#[tokio::test(start_paused = true)]
async fn without_a_running_hub_the_devices_are_listed() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    bench.hub.set_running(false);
    let devices = hub.devices(&cx).await.expect("found directly");
    assert_eq!(devices.iter().map(|device| device.key.0.as_str()).collect::<Vec<_>>(), [b1.as_str()]);
    let sources = hub.sources(&cx).await.expect("the sources");
    assert_eq!(
        sources,
        DeviceSourcesOwned {
            hub: false,
            usb: true,
            lan: true,
            in_process: true,
            rtt: false,
            discover: false,
            sound: SoundCardsOwned::Unsearched,
            serial: SerialPortsOwned::Unsearched,
        }
    );
}

#[tokio::test(start_paused = true)]
async fn a_role_must_exist() {
    let bench = Bench::new();
    let hub = bench.served.hub();
    let connected = hub.connect(&Bench::person(), role("PW-9")).await;
    assert_eq!(refused(connected), Some(HubError::Lookup { lookup: LookupError::UnknownRole }));
    let bound = hub.bind(&Bench::person(), role("portwright0"), key("usb:1209:0001:none")).await;
    assert_eq!(refused(bound), Some(HubError::UnknownDevice));
}

/// `hub.identify` acts on hardware: an agent's call waits for the person.
#[tokio::test(start_paused = true)]
async fn an_agents_identify_asks_the_person_first() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    bench
        .served
        .hub()
        .bind(&Bench::person(), role("portwright0"), key(&b1))
        .await
        .expect("a found device");
    let served = Arc::clone(&bench.served);
    let call = tokio::spawn(async move { served.hub().identify(&Bench::agent(), role("portwright0")).await });
    let pending = bench.pending().await;
    assert_eq!(pending[0].path.as_str(), "hub.identify");
    assert!(bench.hub.identified().is_empty(), "nothing blinks before the answer");
    bench.approve_next().await;
    call.await.expect("the task ends").expect("approved");
    assert_eq!(bench.hub.identified(), [b1]);
}

#[tokio::test(start_paused = true)]
async fn an_open_device_stays_mounted_under_the_role_it_has() {
    let bench = Bench::new();
    let (a, first) = plug(&bench, "A");
    let (b, second) = plug(&bench, "B");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.connect(&cx, role("portwright0")).await.expect("A has it");
    hub.connect(&cx, role("portwright1")).await.expect("B has it");

    hub.bind(&cx, role("dut"), key(&a)).await.expect("a new name");
    cycle(&bench, "dut").await.expect("A is open under its new name");
    assert!(cycle(&bench, "portwright0").await.is_err(), "A left portwright0");
    assert_eq!((first.cycles().len(), second.cycles().len()), (1, 0));

    hub.bind(&cx, role("dut"), key(&b)).await.expect("B takes the name");
    cycle(&bench, "dut").await.expect("B is open");
    assert_eq!((first.cycles().len(), second.cycles().len()), (1, 1), "dut never reaches A again");
}

#[tokio::test(start_paused = true)]
async fn a_removed_role_leaves_the_session() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.bind(&cx, role("dut"), key(&b1)).await.expect("a found device");
    hub.bind(&cx, role("dut2"), key(&b1)).await.expect("renamed again");
    let roles = hub.roles(&cx).await.expect("readable").into_inner();
    let dut = roles.iter().find(|r| r.role.0.as_str() == "dut").expect("the old role stays");
    assert_eq!(dut.device, None, "the device left dut for dut2");

    hub.remove(&cx, role("dut")).await.expect("a role of that name");
    let roles = hub.roles(&cx).await.expect("readable").into_inner();
    assert!(roles.iter().all(|r| r.role.0.as_str() != "dut"), "dut is gone");

    let unknown = hub.remove(&cx, role("dut")).await;
    assert_eq!(refused(unknown), Some(HubError::Lookup { lookup: LookupError::UnknownRole }));
}

#[tokio::test(start_paused = true)]
async fn a_role_that_took_another_device_does_not_reach_the_first() {
    let bench = Bench::new();
    let (a, first) = plug(&bench, "A");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.connect(&cx, role("portwright0")).await.expect("A has it");
    bench.hub.unplug(&a);
    let (_, second) = plug(&bench, "B");
    assert!(cycle(&bench, "portwright0").await.is_err(), "portwright0 is B now, which is not open");
    hub.connect(&cx, role("portwright0")).await.expect("B has it");
    cycle(&bench, "portwright0").await.expect("B is open");
    assert_eq!((first.cycles().len(), second.cycles().len()), (0, 1));
}

/// The route of the device bound to `name`, as `hub.devices` tells it.
async fn route_of(bench: &Bench, name: &str) -> Option<DeviceRoute> {
    let devices = bench.served.hub().devices(&Bench::person()).await.expect("the devices");
    let device = devices.iter().find(|device| device.role.as_ref().is_some_and(|role| role.0.as_str() == name));
    device.and_then(|device| device.route)
}

#[tokio::test(start_paused = true)]
async fn an_open_device_moves_into_the_hub_and_back() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.bind(&cx, role("pw0"), key(&b1)).await.expect("a found device");
    let closed = hub.move_to(&cx, role("pw0"), DeviceRoute::Hub).await;
    assert_eq!(
        closed.err().and_then(|e| e.into_api().ok()),
        Some(MoveErrorOwned::NotOpen),
        "only an open device moves"
    );

    hub.connect(&cx, role("pw0")).await.expect("it opens");
    assert_eq!(route_of(&bench, "pw0").await, Some(DeviceRoute::Direct));
    bench.hub.set_running(false);
    hub.move_to(&cx, role("pw0"), DeviceRoute::Hub).await.expect("it moves");
    assert_eq!(route_of(&bench, "pw0").await, Some(DeviceRoute::Hub));
    assert!(hub.sources(&cx).await.expect("the sources").hub, "the move started the hub");
    hub.move_to(&cx, role("pw0"), DeviceRoute::Direct).await.expect("it moves back");
    assert_eq!(route_of(&bench, "pw0").await, Some(DeviceRoute::Direct));
}

#[tokio::test(start_paused = true)]
async fn a_refused_move_names_the_programs_that_use_the_device() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.bind(&cx, role("pw0"), key(&b1)).await.expect("a found device");
    hub.connect(&cx, role("pw0")).await.expect("it opens");
    bench.hub.refuse_moves(&b1, Some((MoveRefusal::InUse, "pw-cli (pid 4242)")));
    let refused = hub.move_to(&cx, role("pw0"), DeviceRoute::Direct).await.err().and_then(|e| e.into_api().ok());
    let programs = MaxLen::new("pw-cli (pid 4242)".to_owned()).expect("short");
    assert_eq!(refused, Some(MoveErrorOwned::InUse { programs }));
    let unbound = hub.move_to(&cx, role("pw9"), DeviceRoute::Hub).await.err().and_then(|e| e.into_api().ok());
    let lookup = HubError::Lookup { lookup: LookupError::UnknownRole };
    assert_eq!(unbound, Some(MoveErrorOwned::Hub { error: lookup }));
}

/// On Windows the LAN waits for Discover (DEV-18): the sources say so, and `hub.discover` starts it once.
#[tokio::test(start_paused = true)]
async fn discover_starts_the_lan_search_that_waits_for_it() {
    let bench = Bench::new();
    bench.hub.wait_for_discover();
    let hub = bench.served.hub();
    let cx = Bench::person();
    let sources = hub.sources(&cx).await.expect("the sources");
    assert!(!sources.lan && sources.discover, "the LAN waits: {sources:?}");

    hub.discover(&cx).await.expect("the search starts");
    let sources = hub.sources(&cx).await.expect("the sources");
    assert!(sources.lan && !sources.discover, "the LAN is searched: {sources:?}");
    hub.discover(&cx).await.expect("a second call does nothing");
}
