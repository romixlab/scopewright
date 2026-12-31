//! The serial ports of a Windows PC. The registry lists the names of the ports there are; what USB device each belongs to
//! is looked up when that list changed.

use super::names::{ftdi_channel, interface_in};
use super::{PcPort, UsbPort, told};
use nusb::{DeviceInfo, MaybeFuture as _};
use std::collections::BTreeMap;
use std::io;
use windows_registry::{Key, LOCAL_MACHINE};

/// The most ports, and the most parts of one key of the registry, looked at.
const ENTRIES_MAX: usize = 4_096;

/// Where Windows tells of the devices it has ever seen.
const DEVICES: &str = r"SYSTEM\CurrentControlSet\Enum";

/// The error a key gives that is not there: `ERROR_FILE_NOT_FOUND`. A PC without ports has no list of them.
const NOT_THERE: i32 = 2;

/// Reads the ports, and what was found of them last.
#[derive(Debug, Default)]
pub(super) struct Ports {
    names: Vec<String>,
    ports: Vec<PcPort>,
}

impl Ports {
    pub(super) fn ports(&mut self) -> io::Result<Vec<PcPort>> {
        let names = names()?;
        if names != self.names {
            let mut usb = usb_ports();
            self.ports = names.iter().map(|name| port(name, usb.remove(name))).collect();
            self.names = names;
        }
        Ok(self.ports.clone())
    }
}

fn port(name: &str, usb: Option<UsbPort>) -> PcPort {
    PcPort {
        name: name.to_owned(),
        // the plain name opens COM1 to COM9 only
        path: format!(r"\\.\{name}").into(),
        usb,
        driver: None,
    }
}

/// The names of the ports there are now.
fn names() -> io::Result<Vec<String>> {
    let ports = match LOCAL_MACHINE.open(r"HARDWARE\DEVICEMAP\SERIALCOMM") {
        Ok(ports) => ports,
        Err(error) if io::Error::from(error.clone()).raw_os_error() == Some(NOT_THERE) => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let values = ports.values()?.take(ENTRIES_MAX);
    let mut names: Vec<String> = values.filter_map(|(_, name)| told(&String::try_from(name).ok()?)).collect();
    names.sort();
    Ok(names)
}

/// The USB device of each port that has one, by the port's name.
fn usb_ports() -> BTreeMap<String, UsbPort> {
    let mut ports = BTreeMap::new();
    // a PC that does not tell its USB devices still has ports
    let Ok(devices) = nusb::list_devices().wait() else { return ports };
    for device in devices {
        let id = device.instance_id().to_string_lossy().into_owned();
        if let Some(name) = port_name(&id) {
            ports.insert(name, usb(&device, None));
        }
        parts_of(&device, &id, &mut ports);
        ftdi_ports(&device, &mut ports);
    }
    ports
}

/// The ports that are one interface of `device`, whose id is `id`.
fn parts_of(device: &DeviceInfo, id: &str, ports: &mut BTreeMap<String, UsbPort>) {
    let Some(prefix) = key(id).and_then(|key| key.get_string("ParentIdPrefix").ok()) else {
        return;
    };
    let start = format!("VID_{:04X}&PID_{:04X}&MI_", device.vendor_id(), device.product_id());
    for kind in keys("USB").into_iter().filter(|kind| kind.to_ascii_uppercase().starts_with(&start)) {
        for part in keys(&format!(r"USB\{kind}")).into_iter().filter(|part| part.starts_with(&prefix)) {
            let id = format!(r"USB\{kind}\{part}");
            if let Some(name) = port_name(&id) {
                ports.insert(name, usb(device, interface_in(&id)));
            }
        }
    }
}

/// The ports of `device` that FTDI's driver keeps on a bus of its own.
fn ftdi_ports(device: &DeviceInfo, ports: &mut BTreeMap<String, UsbPort>) {
    let Some(serial) = device.serial_number() else { return };
    for port in keys("FTDIBUS") {
        let Some(channel) = ftdi_channel(&port, (device.vendor_id(), device.product_id()), serial) else {
            continue;
        };
        if let Some(name) = port_name(&format!(r"FTDIBUS\{port}\0000")) {
            ports.insert(name, usb(device, Some(channel)));
        }
    }
}

fn usb(device: &DeviceInfo, interface: Option<u8>) -> UsbPort {
    let chain: Vec<String> = device.port_chain().iter().map(ToString::to_string).collect();
    UsbPort {
        vid: device.vendor_id(),
        pid: device.product_id(),
        maker: device.manufacturer_string().and_then(told),
        product: device.product_string().and_then(told),
        serial: device.serial_number().and_then(told),
        place: format!("{}-{}", device.bus_id(), chain.join(".")),
        interface,
    }
}

/// The name of the port the device `id` is.
fn port_name(id: &str) -> Option<String> {
    told(&key(&format!(r"{id}\Device Parameters"))?.get_string("PortName").ok()?)
}

fn key(id: &str) -> Option<Key> {
    LOCAL_MACHINE.open(format!(r"{DEVICES}\{id}")).ok()
}

/// The names of the keys below the device or bus `id`.
fn keys(id: &str) -> Vec<String> {
    let below = key(id);
    below
        .as_ref()
        .and_then(|key| key.keys().ok())
        .map(|keys| keys.take(ENTRIES_MAX).collect())
        .unwrap_or_default()
}
