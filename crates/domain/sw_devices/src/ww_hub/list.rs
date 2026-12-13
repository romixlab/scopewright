//! The hub's list of devices as the session sees it.

use super::device::OpenedDevices;
use crate::port::{Found, Presence, Route};
use ww_hub_api::{DeviceEntryOwned, DeviceStateOwned, HolderOwned};

/// The mode of a holder that has the device itself, as its lock file says it.
const HOLDER_DIRECT: &str = "direct";

/// The device of `entry`, with what this app knows of it from `opened`.
pub(super) fn found(entry: DeviceEntryOwned, opened: &OpenedDevices) -> Found {
    let ours = opened.has(&entry.key);
    let (presence, route, holder) = standing(&entry.state, entry.tunnels, ours);
    let firmware = opened.firmware(&entry.key).map(str::to_owned);
    Found {
        key: entry.key,
        product: entry.product,
        serial: entry.serial,
        api: entry.api,
        presence,
        location: entry.location,
        firmware,
        route,
        holder,
    }
}

/// Where a device in `state` with `tunnels` connections through the hub stands, how it is reached, and who else has
/// it; `ours` when this app opened it.
fn standing(state: &DeviceStateOwned, tunnels: u32, ours: bool) -> (Presence, Option<Route>, Option<String>) {
    match state {
        DeviceStateOwned::Absent => (Presence::Gone, None, None),
        // The hub saw the device before it saw this app's hold on it: a direct one, as it does not have the device.
        DeviceStateOwned::Present | DeviceStateOwned::Faulted { .. } if ours => (Presence::Open, Some(Route::Direct), None),
        DeviceStateOwned::Present | DeviceStateOwned::Faulted { .. } => (Presence::Present, None, None),
        DeviceStateOwned::Open if ours => (Presence::Open, Some(Route::Hub), None),
        // The hub keeps a device open for a while after its last client left.
        DeviceStateOwned::Open if tunnels == 0 => (Presence::Present, None, None),
        DeviceStateOwned::Open => (Presence::Busy, Some(Route::Hub), None),
        DeviceStateOwned::HeldElsewhere { holder } if ours => (Presence::Open, Some(route_of(holder)), None),
        DeviceStateOwned::HeldElsewhere { holder } => (Presence::Busy, Some(route_of(holder)), Some(holder.program.clone())),
        DeviceStateOwned::Lent { claim } => (Presence::Busy, None, Some(claim.purpose.clone())),
        // A state of a later hub.
        DeviceStateOwned::Unknown(_) => (Presence::Busy, None, None),
    }
}

fn route_of(holder: &HolderOwned) -> Route {
    if holder.mode == HOLDER_DIRECT { Route::Direct } else { Route::Hub }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(mode: &str) -> DeviceStateOwned {
        let holder = HolderOwned {
            pid: 7,
            program: "ww".into(),
            exe: "/usr/bin/ww".into(),
            mode: mode.into(),
            since_ms: 0,
        };
        DeviceStateOwned::HeldElsewhere { holder }
    }

    #[test]
    fn an_open_device_of_this_app_names_its_route() {
        assert_eq!(standing(&held("direct"), 0, true), (Presence::Open, Some(Route::Direct), None));
        assert_eq!(standing(&DeviceStateOwned::Present, 0, true), (Presence::Open, Some(Route::Direct), None));
        assert_eq!(standing(&DeviceStateOwned::Open, 1, true), (Presence::Open, Some(Route::Hub), None));
    }

    #[test]
    fn another_program_makes_a_device_busy() {
        assert_eq!(standing(&held("direct"), 0, false), (Presence::Busy, Some(Route::Direct), Some("ww".into())));
        assert_eq!(standing(&DeviceStateOwned::Open, 1, false), (Presence::Busy, Some(Route::Hub), None));
    }

    #[test]
    fn a_device_the_hub_keeps_for_nobody_is_free() {
        assert_eq!(standing(&DeviceStateOwned::Open, 0, false), (Presence::Present, None, None));
    }
}
