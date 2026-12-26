//! The device list as the session sees it.

use super::device::OpenedDevices;
use crate::client::cut;
use crate::port::{Found, Presence, Route};
use sw_api::sw_api_types::{PRODUCT_MAX, ROLE_MAX};
use sw_api::sw_devices_api::{API_NAME_MAX, FIRMWARE_MAX, HOLDER_MAX, LOCATION_MAX, SERIAL_MAX};
use wire_weaver_client::device_list::{DeviceState, ListedDevice};
use wire_weaver_client::holders::Mode;

/// Where this app's connection to a device goes: `None` while it has the device not open, `Some(None)` while its
/// connection is not up.
pub(super) type Ours = Option<Option<Route>>;

/// The `device` listed, with what this app knows of it from `opened`. A text longer than the `hub` commands carry is
/// cut: it comes from the device or another program, and one long name must not hide the whole list.
pub(super) fn found(device: &ListedDevice, opened: &OpenedDevices) -> Found {
    let ours = opened.route(&device.key);
    let (presence, route, holder) = standing(device, ours);
    let info = &device.info;
    let api = info.api.as_ref();
    Found {
        key: device.key.clone(),
        product: cut(&info.product, PRODUCT_MAX),
        short_name: api.and_then(|api| api.short_name.as_deref()).map(|short_name| cut(short_name, ROLE_MAX)),
        board: api.and_then(|api| api.board.as_deref()).map(|board| cut(board, ROLE_MAX)),
        serial: info.serials.first().map(|serial| cut(serial, SERIAL_MAX)).unwrap_or_default(),
        api: api.map(|api| cut(&format!("{}@{}", api.gid, api.version), API_NAME_MAX)),
        presence,
        location: (!info.location.is_empty()).then(|| cut(&info.location, LOCATION_MAX)),
        firmware: opened.firmware(&device.key).map(|line| cut(line, FIRMWARE_MAX)),
        route,
        holder: holder.map(|holder| cut(holder, HOLDER_MAX)),
    }
}

/// Where `device` stands, how it is reached, and who else has it; `ours` is this app's connection to it.
fn standing(device: &ListedDevice, ours: Ours) -> (Presence, Option<Route>, Option<&str>) {
    match (&device.state, ours) {
        (DeviceState::Absent, _) => (Presence::Gone, None, None),
        (_, Some(route)) => (Presence::Open, route, None),
        // A connection this app closed leaves its lock file a moment.
        (DeviceState::Held(_), None) if device.is_held_here() => (Presence::Present, None, None),
        (DeviceState::Present | DeviceState::Faulted(_), None) => (Presence::Present, None, None),
        // The hub keeps a device open for a while after its last client left.
        (DeviceState::Open, None) if device.tunnels == 0 => (Presence::Present, None, None),
        (DeviceState::Open, None) => (Presence::Busy, Some(Route::Hub), None),
        (DeviceState::Held(holder), None) => (Presence::Busy, Some(route_of(holder.mode)), Some(&holder.program)),
        (DeviceState::Lent { purpose, .. }, None) => (Presence::Busy, None, Some(purpose)),
        // A state of a later wire_weaver.
        (_, None) => (Presence::Busy, None, None),
    }
}

fn route_of(mode: Mode) -> Route {
    match mode {
        Mode::Direct => Route::Direct,
        Mode::Hub => Route::Hub,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;
    use wire_weaver_client::DeviceInfo;
    use wire_weaver_client::device_list::{Reach, Transport};
    use wire_weaver_client::holders::Holder;

    fn listed(state: DeviceState, tunnels: u32) -> ListedDevice {
        let key = "usb:c0de:cafe:A1";
        let info = DeviceInfo {
            location: "usb 3-1".to_owned(),
            manufacturer: String::new(),
            product: "portwright".to_owned(),
            serials: vec!["A1".to_owned()],
            user_label: String::new(),
            api: None,
            usb: None,
        };
        ListedDevice {
            key: key.to_owned(),
            transport: Transport::of_key(key),
            reach: Reach::Both,
            state,
            tunnels,
            info,
            urls: Vec::new(),
        }
    }

    fn held(pid: u32, mode: Mode) -> DeviceState {
        DeviceState::Held(Box::new(Holder {
            pid,
            program: "ww".to_owned(),
            exe: "/usr/bin/ww".to_owned(),
            mode,
            since: UNIX_EPOCH,
            ww_version: String::new(),
            kind: String::new(),
            user: String::new(),
            host: String::new(),
            label: String::new(),
            purpose: String::new(),
            instance_id: 0,
            handover: String::new(),
        }))
    }

    #[test]
    fn an_open_device_of_this_app_names_its_route() {
        let direct = listed(held(std::process::id(), Mode::Direct), 0);
        assert_eq!(standing(&direct, Some(Some(Route::Direct))), (Presence::Open, Some(Route::Direct), None));
        let hub = listed(DeviceState::Open, 1);
        assert_eq!(standing(&hub, Some(Some(Route::Hub))), (Presence::Open, Some(Route::Hub), None));
        assert_eq!(standing(&hub, Some(None)), (Presence::Open, None, None), "on its way between the routes");
    }

    #[test]
    fn another_program_makes_a_device_busy() {
        let held = listed(held(7, Mode::Direct), 0);
        assert_eq!(standing(&held, None), (Presence::Busy, Some(Route::Direct), Some("ww")));
        assert_eq!(standing(&listed(DeviceState::Open, 1), None), (Presence::Busy, Some(Route::Hub), None));
    }

    #[test]
    fn a_device_nobody_uses_is_free() {
        assert_eq!(standing(&listed(DeviceState::Open, 0), None), (Presence::Present, None, None), "kept by the hub");
        let closed = listed(held(std::process::id(), Mode::Direct), 0);
        assert_eq!(standing(&closed, None), (Presence::Present, None, None), "closed by this app");
        assert_eq!(standing(&listed(DeviceState::Absent, 0), None), (Presence::Gone, None, None));
    }

    #[test]
    fn the_short_name_and_the_board_come_from_the_api() {
        let mut device = listed(DeviceState::Present, 0);
        device.info.api = Some(wire_weaver_client::ApiInfo {
            gid: "portwright_api".to_owned(),
            version: "0.3.0".parse().expect("a version"),
            signature: wire_weaver_client::ww_version::ApiHashOwned { hash: Vec::new() },
            short_name: Some("pw".to_owned()),
            board: Some("b153b".to_owned()),
        });
        let found = found(&device, &OpenedDevices::default());
        assert_eq!(found.short_name.as_deref(), Some("pw"));
        assert_eq!(found.board.as_deref(), Some("b153b"), "listed before it is opened");
        assert_eq!(found.api.as_deref(), Some("portwright_api@0.3.0"));
        assert_eq!(found.serial, "A1");
    }
}
