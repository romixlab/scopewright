//! The devices this app opens: how each is reached, and what it tells of itself.

use super::{HubAt, marks};
use crate::port::PortError;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use wire_weaver::call::Error;
use wire_weaver_client::hub::HubMode;
use wire_weaver_client::ww_si::{self, Secs, exact_units};
use wire_weaver_client::{ClientConfig, ClientKind, ClientMeta, Commander, ConnectionState, DynClient};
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

/// The devices this app has open, by the hub's key, and the firmware of those it opened.
#[derive(Default)]
pub(super) struct OpenedDevices {
    open: BTreeMap<String, Arc<DynClient>>,
    /// The keys of devices being opened, so one device is never opened twice.
    opening: BTreeSet<String>,
    firmware: BTreeMap<String, String>,
}

impl OpenedDevices {
    pub(super) fn has(&self, key: &str) -> bool {
        self.open.contains_key(key)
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

/// The vendor, product and serial of a USB device's key, `usb:<vid>:<pid>:<serial>`.
fn usb_key(key: &str) -> Option<(u16, u16, &str)> {
    let mut parts = key.strip_prefix("usb:")?.splitn(3, ':');
    let vid = u16::from_str_radix(parts.next()?, 16).ok()?;
    let pid = u16::from_str_radix(parts.next()?, 16).ok()?;
    let serial = parts.next()?;
    Some((vid, pid, serial))
}

/// How the device of `key` is reached: a USB device of this PC directly unless the hub has it, any other, and every
/// device of a hub at a socket of its own, through the hub.
// TODO(DEV-9): move an open device between the direct route and the hub
fn config(at: &HubAt, key: &str) -> ClientConfig {
    let config = ClientConfig::new().client_meta(ClientMeta::new().kind(ClientKind::Gui).app_version(env!("CARGO_PKG_VERSION")));
    match (at, usb_key(key)) {
        (HubAt::Socket(socket), _) => config.hub_device_at(socket.display().to_string(), key),
        (HubAt::User, Some((vid, pid, serial))) if !serial.is_empty() => {
            config.usb_vid_pid(vid, pid).serial_eq(serial.to_owned()).hub(HubMode::Auto)
        }
        (HubAt::User, _) => config.hub_device(key),
    }
}

/// Opens the device of `key`; the hub may take it over later, as other programs ask for it.
pub(super) async fn connect(at: &HubAt, key: &str) -> Result<DynClient, PortError> {
    connect_with(config(at, key).allow_handover(true)).await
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

/// Blinks the device of `key` over a connection of its own, closed right after.
pub(super) async fn identify_closed(at: &HubAt, key: &str) -> Result<(), PortError> {
    let device = connect_with(config(at, key).traits_only()).await?;
    let blinked = identify(&device).await;
    let closed = device.disconnect().asynch().await.map_err(|e| PortError::Hub(Error::unavailable(e)));
    blinked.and(closed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_usb_key_names_vendor_product_and_serial() {
        assert_eq!(usb_key("usb:c0de:cafe:B135-0042"), Some((0xc0de, 0xcafe, "B135-0042")));
        assert_eq!(usb_key("usb:c0de:cafe:"), Some((0xc0de, 0xcafe, "")));
        assert_eq!(usb_key("rtt:000123:STM32H7"), None);
        assert_eq!(usb_key("usb:xyz:cafe:1"), None);
    }
}
