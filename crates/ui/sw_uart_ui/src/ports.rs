//! Every serial port a terminal may open: the devices the hub finds and, of those that are open, the places of
//! `ww_uart::Uart` in their APIs. A serial port of the PC is a device whose API has one UART.

use egui::Context;
use std::collections::HashMap;
use sw_api::Caller;
use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceState, HubError, SOUND_KEY_PREFIX};
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use sw_tree::device::{self, Reached, Target};
use sw_tree::{Path, TraitRef, walk};
use sw_uart::port::{UART_CRATE, UART_TRAIT};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use wire_weaver::call::CallError;
use ww_si::Millis;

/// What the hub's key of a serial port of the PC begins with. Its API has one UART, so its port is known before it is open.
const SERIAL_KEY_PREFIX: &str = "serial:";

/// The path of that UART.
const SERIAL_PORT: &str = "uart";

/// How long after a read that failed the ports are read again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// The ports of a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ports {
    /// Their paths in its API: "uart\[0\]".
    Known(Vec<String>),
    /// They are read once the device is connected.
    Unopened,
    /// They were not read, for this reason.
    Failed(String),
}

/// A device that may have ports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortDevice {
    /// Its role in the session; `None` while it has none, and nothing can reach it.
    pub role: Option<String>,
    /// What a person calls it: its label, else its product.
    pub name: String,
    /// Where it is, for a serial port of the PC ("ttyUSB0"); else its serial number.
    pub place: String,
    /// Where it stands.
    pub state: DeviceState,
    /// Its ports.
    pub ports: Ports,
    /// What it is kept by on this PC: product and serial number, else the hub's key.
    kept_as: String,
}

/// A port that can be opened by its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortRow {
    /// The role of its device.
    pub role: String,
    /// Its path in the device's API.
    pub port: String,
    /// "portwright uart\[0\]", or "FT232R USB UART ttyUSB0" for a serial port of the PC.
    pub title: String,
}

impl PortDevice {
    fn of(info: &DeviceInfoOwned, ports: Ports) -> Self {
        let (product, serial) = (info.product.as_str(), info.serial.as_str());
        let label = info.label.as_ref().map(|label| label.as_str()).filter(|label| !label.is_empty());
        let place = if is_serial(info) {
            // "usb 3-1.2 ttyUSB0": the name the system gives it comes last
            info.location.as_str().split_whitespace().next_back().unwrap_or(serial)
        } else {
            serial
        };
        Self {
            role: info.role.as_ref().map(|role| role.0.as_str().to_owned()),
            name: label.unwrap_or(product).to_owned(),
            place: place.to_owned(),
            state: info.state,
            ports,
            kept_as: if serial.is_empty() {
                info.key.0.as_str().to_owned()
            } else {
                format!("{product}/{serial}")
            },
        }
    }

    /// The name this PC keeps the settings of its port at `path` by.
    pub fn kept_as(&self, path: &str) -> String {
        format!("{}/{path}", self.kept_as)
    }

    /// What a person calls its port at `path`.
    pub fn title(&self, path: &str) -> String {
        let port = if path == SERIAL_PORT { self.place.as_str() } else { path };
        format!("{} {port}", self.name).trim_end().to_owned()
    }

    /// Its ports that can be opened now, or once it is connected.
    pub fn rows(&self) -> impl Iterator<Item = PortRow> + '_ {
        let known = match &self.ports {
            Ports::Known(paths) => paths.as_slice(),
            Ports::Unopened | Ports::Failed(_) => &[],
        };
        let role = self.role.as_deref();
        known.iter().filter_map(move |path| {
            Some(PortRow {
                role: role?.to_owned(),
                port: path.clone(),
                title: self.title(path),
            })
        })
    }
}

/// Follows the devices of the session and their ports.
pub struct PortList {
    api: Api,
    feed: Feed<Vec<PortDevice>, Failed, Changes>,
    devices: Vec<PortDevice>,
    is_read: bool,
    trouble: Option<String>,
}

impl PortList {
    /// Follows the ports of the session `api` calls.
    pub fn new(api: Api) -> Self {
        let feed = sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles));
        Self { api, feed, devices: Vec::new(), is_read: false, trouble: None }
    }

    /// Takes in what was read since the last call, and reads again what changed; never waits. Whether the list is another
    /// one now.
    pub fn poll(&mut self, ctx: &Context) -> bool {
        let api = &self.api;
        let answers = self.feed.poll(ctx, || sw_panels::run(api, Spec::read("uart.ports"), read));
        let mut is_new = false;
        for devices in answers.into_iter().flatten() {
            is_new |= !self.is_read || self.devices != devices;
            (self.devices, self.is_read, self.trouble) = (devices, true, None);
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.trouble = Some(why);
        }
        is_new
    }

    /// The devices that may have ports, those gone among them.
    pub fn devices(&self) -> &[PortDevice] {
        &self.devices
    }

    /// The device of `role`.
    pub fn device(&self, role: &str) -> Option<&PortDevice> {
        self.devices.iter().find(|device| device.role.as_deref() == Some(role))
    }

    /// Every port that can be opened by its path.
    pub fn rows(&self) -> Vec<PortRow> {
        let here = self.devices.iter().filter(|device| device.state != DeviceState::Gone);
        here.flat_map(PortDevice::rows).collect()
    }

    /// Whether the devices were read once.
    pub fn is_read(&self) -> bool {
        self.is_read
    }

    /// Why the last read failed; the list before it stays.
    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }
}

/// Whether the device `info` is a serial port of the PC.
fn is_serial(info: &DeviceInfoOwned) -> bool {
    info.key.0.as_str().starts_with(SERIAL_KEY_PREFIX)
}

/// Reads the devices and, of those that are open, their ports. A session without a hub has none to list.
async fn read(api: Caller) -> Result<Vec<PortDevice>, Failed> {
    let listed = match api.hub().devices(&api.cx()).await {
        Ok(listed) => listed.into_inner(),
        Err(CallError::Api(HubError::NoHub) | CallError::Unavailable(_)) => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut devices = Vec::new();
    for info in listed.iter().filter(|info| !info.key.0.as_str().starts_with(SOUND_KEY_PREFIX)) {
        let ports = match &info.role {
            _ if is_serial(info) => Ports::Known(vec![SERIAL_PORT.to_owned()]),
            Some(role) if info.state == DeviceState::Open => uarts(&api, role.0.as_str()).await.map_or_else(Ports::Failed, Ports::Known),
            _ => Ports::Unopened,
        };
        devices.push(PortDevice::of(info, ports));
    }
    Ok(devices)
}

/// The paths of the UARTs in the API of the device of `role`; none for one that answers no introspection.
///
/// # Errors
///
/// Why its API or an array on the way was not read, in words.
async fn uarts(api: &Caller, role: &str) -> Result<Vec<String>, String> {
    let reached = device::reach(api.clone(), role.to_owned()).await.map_err(|error| error.to_string())?;
    let Reached::Up { model: Some(tagged), .. } = reached else {
        return Ok(Vec::new());
    };
    let to = Target::new(role, &tagged);
    let is_uart = |named: &TraitRef| named.krate == UART_CRATE && named.name == UART_TRAIT;
    let mut indices: HashMap<Path, Vec<u32>> = HashMap::new();
    loop {
        let found = walk(&tagged.model, &is_uart, &|path| indices.get(path).map(Vec::as_slice)).map_err(|error| error.to_string())?;
        if found.unread.is_empty() {
            let named = found.open.iter().map(|(path, _)| path.named(&tagged.model).map_err(|error| error.to_string()));
            return named.collect();
        }
        // each turn reads the arrays one level deeper, and the walk names no more than its own limit
        for array in found.unread {
            let valid = device::indices(api.clone(), to.clone(), array.wire()).await.map_err(|error| error.to_string())?;
            indices.insert(array, valid);
        }
    }
}
