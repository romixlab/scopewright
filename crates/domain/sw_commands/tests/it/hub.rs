//! The hub through the gate: devices the fake hub finds, bound to roles, connected under them, blinked.

use crate::Bench;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api_types::{DeviceKeyOwned, LookupError, RoleOwned};
use sw_devices_api::{DeviceState, Hub as _, HubError};
use sw_fake_device::{FakePortwright, vbus_cycle_args, vbus_cycle_path};
use wire_weaver::call::CallError;
use wire_weaver::ww_api::mount::MountNameOwned;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

fn role(text: &str) -> RoleOwned {
    RoleOwned(MaxLen::new(text.to_owned()).expect("short"))
}

fn key(text: &str) -> DeviceKeyOwned {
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
fn plug(bench: &Bench, serial: &str) -> (String, Arc<FakePortwright>) {
    let device = Arc::new(FakePortwright::new());
    (bench.hub.plug("portwright", serial, device.clone()), device)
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
    assert_eq!((found.key.0.as_str(), found.state, found.role.as_ref()), (b1.as_str(), DeviceState::Present, None));

    hub.bind(&cx, role("PW-2"), key(&b1)).await.expect("a found device");
    hub.connect(&cx, role("PW-2")).await.expect("bound");
    let devices = hub.devices(&cx).await.expect("the hub runs").into_inner();
    assert_eq!(devices[0].state, DeviceState::Open);
    assert_eq!(devices[0].role.as_ref().map(|r| r.0.as_str()), Some("PW-2"));

    let index = bench
        .served
        .devices_index_of(&cx, MountNameOwned(MaxLen::new("PW-2".to_owned()).expect("short")))
        .await
        .expect("readable");
    let slot = bench.served.devices(&cx, index.expect("mounted")).await.expect("PW-2 is there");
    let args = vbus_cycle_args(Millis::new(100)).expect("the arguments serialize");
    slot.call(&cx, &vbus_cycle_path(), args).await.expect("the cycle runs");
    assert_eq!(device.cycles().len(), 1, "the call reached the device behind PW-2");

    hub.disconnect(&cx, role("PW-2")).await.expect("connected");
    assert_eq!(hub.devices(&cx).await.expect("the hub runs")[0].state, DeviceState::Present);
}

#[tokio::test(start_paused = true)]
async fn a_pinned_role_waits_for_its_own_device() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.bind(&cx, role("PW-1"), key(&b1)).await.expect("a found device");
    hub.pin(&cx, role("PW-1"), true).await.expect("bound");
    bench.hub.unplug(&b1);
    plug(&bench, "B2");
    let roles = hub.roles(&cx).await.expect("readable").into_inner();
    assert_eq!((roles[0].device.as_ref(), roles[0].pinned), (None, true), "B2 is not its device");
    assert_eq!(refused(hub.connect(&cx, role("PW-1")).await), Some(HubError::Unbound));

    plug(&bench, "B1");
    let roles = hub.roles(&cx).await.expect("readable").into_inner();
    assert_eq!(roles[0].device.as_ref().map(|k| k.0.as_str()), Some(b1.as_str()), "B1 came back");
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
async fn without_a_running_hub_the_roles_stand() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.bind(&cx, role("PW-1"), key(&b1)).await.expect("a found device");
    bench.hub.set_running(false);
    assert_eq!(refused(hub.devices(&cx).await), Some(HubError::NoHub));
    assert_eq!(hub.roles(&cx).await.expect("the session's").len(), 1);
    assert_eq!(refused(hub.identify(&cx, role("PW-1")).await), Some(HubError::NoHub));
}

#[tokio::test(start_paused = true)]
async fn a_role_must_exist() {
    let bench = Bench::new();
    let hub = bench.served.hub();
    let connected = hub.connect(&Bench::person(), role("PW-9")).await;
    assert_eq!(refused(connected), Some(HubError::Lookup { lookup: LookupError::UnknownRole }));
    let bound = hub.bind(&Bench::person(), role("PW-1"), key("usb:1209:0001:none")).await;
    assert_eq!(refused(bound), Some(HubError::UnknownDevice));
}

/// `hub.identify` acts on hardware: an agent's call waits for the person.
#[tokio::test(start_paused = true)]
async fn an_agents_identify_asks_the_person_first() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    bench.served.hub().bind(&Bench::person(), role("PW-1"), key(&b1)).await.expect("a found device");
    let served = Arc::clone(&bench.served);
    let call = tokio::spawn(async move { served.hub().identify(&Bench::agent(), role("PW-1")).await });
    let pending = bench.pending().await;
    assert_eq!(pending[0].path.as_str(), "hub.identify");
    assert!(bench.hub.identified().is_empty(), "nothing blinks before the answer");
    bench.approve_next().await;
    call.await.expect("the task ends").expect("approved");
    assert_eq!(bench.hub.identified(), [b1]);
}
