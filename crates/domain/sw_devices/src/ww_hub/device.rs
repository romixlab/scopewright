//! The devices this app opens: how each is reached, and what it tells of itself.

use super::list::Ours;
use super::{HubAt, route};
use crate::client::{Refused, connect_with, identify};
use crate::port::{MoveRefusal, PortError, Route, unknown_route};
use core::time::Duration;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use wire_weaver::call::Error;
use wire_weaver_client::device_list::{ListedDevice, Reach, Transport};
use wire_weaver_client::hub::{HubMode, OpenCounter};
use wire_weaver_client::{ClientConfig, ClientKind, ClientMeta, ConnectionState, DynClient, MoveError, UsbDevice, UsbIdentity};

/// Most devices open at once, as many as the hub's list holds.
pub(super) const OPENED_MAX: usize = sw_api::sw_devices_api::DEVICES_MAX;
/// Most devices whose firmware is kept, in bytes of one line each.
const FIRMWARES_MAX: usize = 256;
/// Opens of a device that never move it into the hub: only a move does (DEV-9).
const NEVER_INTO_HUB: OpenCounter = OpenCounter { opens: f32::MAX, window: Duration::from_secs(1) };

/// The devices this app has open, by the hub's key, and the firmware of those it opened.
#[derive(Default)]
pub(super) struct OpenedDevices {
    open: BTreeMap<String, Arc<DynClient>>,
    /// The keys of devices being opened, so one device is never opened twice.
    opening: BTreeSet<String>,
    firmware: BTreeMap<String, String>,
}

impl OpenedDevices {
    /// Where the connection to the device of `key` goes, see [Ours].
    pub(super) fn route(&self, key: &str) -> Ours {
        let client = self.open.get(key)?;
        let Some(state) = client.cmd().connection_state() else {
            return Some(None);
        };
        let route = match &*state.borrow() {
            ConnectionState::Connected { route: to, .. } => Some(route(*to)),
            _ => None,
        };
        Some(route)
    }

    /// The connection to the device of `key`, while it lives.
    pub(super) fn client(&mut self, key: &str) -> Option<Arc<DynClient>> {
        self.drop_lost();
        self.open.get(key).cloned()
    }

    /// The firmware the device of `key` told, also after it was closed.
    pub(super) fn firmware(&self, key: &str) -> Option<&str> {
        self.firmware.get(key).map(String::as_str)
    }

    /// The connection to the device of `key` when it is open; else the caller is the one to open it, and says with
    /// [Self::finish] how that went.
    pub(super) fn begin(&mut self, key: &str) -> Result<Option<Arc<DynClient>>, PortError> {
        if let Some(client) = self.client(key) {
            return Ok(Some(client));
        }
        if self.open.len() + self.opening.len() >= OPENED_MAX {
            let why = format!("at most {OPENED_MAX} devices are open at once");
            return Err(PortError::Hub(Error::unavailable(why)));
        }
        if !self.opening.insert(key.to_owned()) {
            return Err(PortError::Hub(Error::unavailable("the device is being opened already")));
        }
        Ok(None)
    }

    /// Keeps what opening the device of `key` gave, its connection and its firmware.
    pub(super) fn finish(
        &mut self,
        key: &str,
        opened: Result<(Arc<DynClient>, Option<String>), PortError>,
    ) -> Result<Arc<DynClient>, PortError> {
        self.opening.remove(key);
        let (client, firmware) = opened?;
        self.open.insert(key.to_owned(), client.clone());
        match firmware {
            Some(firmware) if self.firmware.len() < FIRMWARES_MAX || self.firmware.contains_key(key) => {
                self.firmware.insert(key.to_owned(), firmware);
            }
            Some(_) | None => self.forget_firmware(key),
        }
        Ok(client)
    }

    pub(super) fn take(&mut self, key: &str) -> Option<Arc<DynClient>> {
        self.open.remove(key)
    }

    /// Forgets the firmware of the device of `key`: it may come back with another.
    pub(super) fn forget_firmware(&mut self, key: &str) {
        self.firmware.remove(key);
    }

    /// Drops the devices whose connection ended for good.
    pub(super) fn drop_lost(&mut self) {
        self.open.retain(|_, client| {
            let state = client.cmd().connection_state();
            !state.is_some_and(|state| matches!(*state.borrow(), ConnectionState::Disconnected))
        });
    }

    pub(super) fn clear(&mut self) {
        self.open.clear();
    }
}

/// The USB device a key names, `usb:<vid>:<pid>:<serial>` or `usb:<vid>:<pid>@<bus>-<ports>`; `None` for another
/// key or one that names no device alone.
fn usb_key(key: &str) -> Option<UsbDevice> {
    key.parse::<UsbDevice>().ok().filter(|device| device.identity().is_some())
}

/// `config` opening the USB device `device` directly, by its serial number or, without one, its port.
fn usb_direct(config: ClientConfig, device: &UsbDevice) -> ClientConfig {
    let config = config.usb_id(device.id);
    let config = match device.identity() {
        Some(UsbIdentity::Serial(serial)) => config.serial_eq(serial.as_str().to_owned()),
        Some(UsbIdentity::Path(path)) => config.usb_path(path.clone()),
        None => config,
    };
    config.hub(HubMode::Auto).hub_opens(NEVER_INTO_HUB)
}

/// How the device of `key`, as last `listed`, is opened: a USB device directly unless the hub has it open, one found
/// directly alone directly, any other through the hub. No hub is started for it.
fn config(at: &HubAt, key: &str, listed: Option<&ListedDevice>) -> ClientConfig {
    let config = ClientConfig::new().client_meta(ClientMeta::new().kind(ClientKind::Gui).app_version(env!("CARGO_PKG_VERSION")));
    let config = match at {
        HubAt::User(_) => config,
        HubAt::Socket { answer_max, .. } => config.default_timeout(Duration::from(*answer_max)),
    };
    let path = key.split_once(':').map_or("", |(_, path)| path).to_owned();
    let (transport, reach) = listed.map_or((Transport::Other, Reach::Hub), |listed| (listed.transport, listed.reach));
    match (transport, reach, usb_key(key)) {
        (Transport::Usb, Reach::Direct | Reach::Both, Some(device)) => usb_direct(config, &device),
        (Transport::InProcess, Reach::Direct, _) => config.in_process_path(path),
        (Transport::LocalSocket, Reach::Direct, _) => config.ipc_path(path),
        (Transport::UsbSim, Reach::Direct, _) => config.usb_sim_path(path),
        (Transport::Lan, Reach::Direct, _) => config.websocket_urls(listed.map(|listed| listed.urls.clone()).unwrap_or_default()),
        _ => match at {
            HubAt::User(_) => config.hub_device(key),
            HubAt::Socket { path: socket, .. } => config.hub_device_at(socket.display().to_string(), key),
        },
    }
}

/// Opens the device of `key`, as last `listed`; the hub may take it over later, as other programs ask for it.
pub(super) async fn connect(at: &HubAt, key: &str, listed: Option<&ListedDevice>) -> Result<DynClient, PortError> {
    connect_as(at, key, listed, |config| config.allow_handover(true)).await
}

/// Opens the device of `key`, as last `listed`, with its configuration as `adjust` leaves it.
///
/// A hub says of a device whose firmware it cannot talk to that it knows none: one this PC also reaches directly is
/// then asked itself, for the cause alone.
async fn connect_as(
    at: &HubAt,
    key: &str,
    listed: Option<&ListedDevice>,
    adjust: fn(ClientConfig) -> ClientConfig,
) -> Result<DynClient, PortError> {
    let refused = match connect_with(adjust(config(at, key, listed))).await {
        Ok(device) => return Ok(device),
        Err(refused) => PortError::from(refused),
    };
    let both = listed.filter(|listed| listed.reach == Reach::Both);
    if let (PortError::UnknownDevice, Some(both)) = (&refused, both) {
        let direct = ListedDevice { reach: Reach::Direct, ..both.clone() };
        let asked = connect_with(adjust(config(at, key, Some(&direct)))).await;
        if let Err(Refused { error: error @ PortError::Mismatch(_), .. }) = asked {
            return Err(error);
        }
    }
    Err(refused)
}

/// Moves the open `device` to `to`.
pub(super) async fn move_to(device: &DynClient, to: Route) -> Result<(), PortError> {
    let moved = match to {
        Route::Hub => device.cmd().move_to_hub().await,
        Route::Direct => device.cmd().move_to_direct().await,
        Route::Unknown(_) => return Err(unknown_route()),
    };
    moved.map_err(move_error)
}

/// A refused move as the port says it. A connection that cannot move at all is this app's mistake.
fn move_error(error: MoveError) -> PortError {
    let (refusal, reason) = match error {
        MoveError::InUse(programs) => (MoveRefusal::InUse, programs),
        MoveError::NoHub(why) => (MoveRefusal::NoHub, why),
        MoveError::Stayed(why) => (MoveRefusal::Stayed, why),
        MoveError::Lost(why) => (MoveRefusal::Lost, why),
        MoveError::NotConnected => return PortError::NotOpen,
        e => return PortError::Hub(Error::internal(e)),
    };
    PortError::Move { refusal, reason }
}

/// Blinks the device of `key`, as last `listed`, over a connection of its own, closed right after.
pub(super) async fn identify_closed(at: &HubAt, key: &str, listed: Option<&ListedDevice>) -> Result<(), PortError> {
    let device = connect_as(at, key, listed, |config| config.traits_only().clock_sync(false)).await?;
    let blinked = identify(&device).await;
    let closed = device.disconnect().asynch().await.map_err(|e| PortError::Hub(Error::unavailable(e)));
    blinked.and(closed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire_weaver_client::ww_si::Secs;

    #[test]
    fn a_call_waits_as_long_as_the_port_was_told() {
        let at = HubAt::Socket { path: "hub.sock".into(), answer_max: Secs::new(25) };
        for key in ["inproc:dut", "usb:c0de:cafe:B135-0042"] {
            let shown = format!("{:?}", config(&at, key, None));
            assert!(shown.contains("default_timeout: Some(25s)"), "{key}: {shown}");
        }
    }

    #[test]
    fn a_usb_key_names_vendor_product_and_serial_or_port() {
        let serial = usb_key("usb:c0de:cafe:B135-0042").expect("a serial number");
        assert_eq!((serial.id.vid, serial.id.pid), (0xc0de, 0xcafe));
        assert!(matches!(serial.identity(), Some(UsbIdentity::Serial(s)) if s.as_str() == "B135-0042"));
        let port = usb_key("usb:c0de:cafe@3-1.2").expect("a port");
        assert!(
            matches!(port.identity(), Some(UsbIdentity::Path(_))),
            "a board without a serial number, by its port"
        );
        assert!(usb_key("usb:c0de:cafe:").is_none(), "an empty serial number names no device");
        assert!(usb_key("rtt:000123:STM32H7").is_none());
        assert!(usb_key("usb:xyz:cafe:1").is_none());
    }
}
