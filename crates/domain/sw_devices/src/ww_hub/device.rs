//! The devices this app opens: how each is reached, and what it tells of itself.

use super::list::Ours;
use super::{HubAt, marks, route};
use crate::port::{MoveRefusal, PortError, Route, unknown_route};
use core::time::Duration;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use wire_weaver::call::Error;
use wire_weaver_client::device_list::{ListedDevice, Reach, Transport};
use wire_weaver_client::hub::{HubMode, OpenCounter};
use wire_weaver_client::ww_si::{self, Secs};
use wire_weaver_client::{ClientConfig, ClientKind, ClientMeta, Commander, ConnectionState, DynClient, MoveError, UsbDevice, UsbIdentity};
use ww_firmware_info::{FirmwareSummaryOwned, VersionOwned};
use ww_indication::Second;

/// Most devices open at once, as many as the hub's list holds.
pub(super) const OPENED_MAX: usize = sw_api::sw_devices_api::DEVICES_MAX;
/// Most devices whose firmware is kept, in bytes of one line each.
const FIRMWARES_MAX: usize = 256;
/// How long a device blinks to be found.
const IDENTIFY: Secs<u32> = Secs::new(3);
/// The status a hub refuses a device with that it does not know (`ww_byte_stream::Status::UnknownDevice`).
const HUB_UNKNOWN_DEVICE: u8 = 1;
/// How many characters of a commit a firmware line shows, as git's short form.
const COMMIT_CHARS: usize = 7;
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
    connect_with(config(at, key, listed).allow_handover(true)).await
}

async fn connect_with(config: ClientConfig) -> Result<DynClient, PortError> {
    let connected = DynClient::from_config(config).connect().await;
    connected.map_err(|e| match e.downcast_ref::<wire_weaver_client::Error>() {
        Some(wire_weaver_client::Error::DeviceNotFound { .. }) => PortError::UnknownDevice,
        Some(wire_weaver_client::Error::HubRefused { status: HUB_UNKNOWN_DEVICE, .. }) => PortError::UnknownDevice,
        _ => PortError::Hub(Error::unavailable(e)),
    })
}

/// Closes `client`, once the device let go.
pub(super) async fn close(client: Arc<DynClient>) -> Result<(), PortError> {
    client.disconnect().asynch().await.map_err(|e| PortError::Hub(Error::unavailable(e)))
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

/// Clients of the standard traits a device may serve anywhere in its API.
macro_rules! trait_client {
    ($client:ident, $module:ident, $krate:ident :: $tr:ident, $gid:path) => {
        struct $client {
            cmd: Commander,
        }

        impl $client {
            fn new(device: &DynClient) -> Self {
                Self { cmd: device.global_attachment($gid, stringify!($tr)).cmd_tx_take() }
            }
        }

        #[cfg_attr(
            not(test),
            expect(clippy::wildcard_imports, reason = "the generated client names what it needs from the parent module")
        )]
        mod $module {
            use super::*;
            wire_weaver::ww_codegen!(
                $krate :: $tr for $client,
                client = "trait_client",
                no_alloc = false,
                use_async = true,
            );
        }
    };
}

trait_client!(
    FirmwareInfoClient,
    firmware_info_client,
    ww_firmware_info::FirmwareInfo,
    ww_firmware_info::FIRMWARE_INFO_FULL_GID
);
trait_client!(IndicationClient, indication_client, ww_indication::Indication, ww_indication::INDICATION_FULL_GID);

/// The firmware `device` runs, in one line; `None` when it does not tell.
pub(super) async fn firmware(device: &DynClient) -> Option<String> {
    match FirmwareInfoClient::new(device).read_FIRMWARE().read().await {
        Ok(summary) => Some(firmware_line(&summary)),
        Err(e) => {
            marks::no_firmware(&e);
            None
        }
    }
}

/// "portwright 0.5.0 (a1b2c3d-dirty)".
fn firmware_line(summary: &FirmwareSummaryOwned) -> String {
    let built = format!("{} {}", summary.name.as_str(), version(&summary.version));
    match &summary.git {
        Some(git) => {
            let commit: String = git.commit.iter().map(|byte| format!("{byte:02x}")).collect();
            let dirty = if git.dirty { "-dirty" } else { "" };
            format!("{built} ({}{dirty})", commit.get(..COMMIT_CHARS).unwrap_or(&commit))
        }
        None => built,
    }
}

/// "0.5.0-rc.1+b2".
fn version(version: &VersionOwned) -> String {
    let pre = version.pre.as_ref().map(|pre| format!("-{}", pre.as_str())).unwrap_or_default();
    let build = version.build.as_ref().map(|build| format!("+{}", build.as_str())).unwrap_or_default();
    format!("{}.{}.{}{pre}{build}", version.major.0, version.minor.0, version.patch.0)
}

/// Blinks `device` for [IDENTIFY].
pub(super) async fn identify(device: &DynClient) -> Result<(), PortError> {
    let blinked = IndicationClient::new(device).identify(Second::from(IDENTIFY)).call().await;
    blinked.map_err(|e| PortError::Hub(Error::unavailable(e)))
}

/// Blinks the device of `key`, as last `listed`, over a connection of its own, closed right after.
pub(super) async fn identify_closed(at: &HubAt, key: &str, listed: Option<&ListedDevice>) -> Result<(), PortError> {
    let device = connect_with(config(at, key, listed).traits_only()).await?;
    let blinked = identify(&device).await;
    let closed = device.disconnect().asynch().await.map_err(|e| PortError::Hub(Error::unavailable(e)));
    blinked.and(closed)
}

#[cfg(test)]
mod tests {
    use super::*;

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
