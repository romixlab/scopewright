//! The serial ports of a Mac: the `/dev/cu.*` files, which open without waiting for a carrier. What USB device each
//! belongs to is looked up when that list changed.

use super::names::mac_part;
use super::{PcPort, UsbPort, told};
use nusb::{DeviceInfo, MaybeFuture as _};
use std::{fs, io};

/// The most files of `/dev` looked at.
const FILES_MAX: usize = 16_384;

/// Reads the ports, and what was found of them last.
#[derive(Debug, Default)]
pub(super) struct Ports {
    names: Vec<String>,
    ports: Vec<PcPort>,
}

impl Ports {
    pub(super) fn ports(&mut self) -> io::Result<Vec<PcPort>> {
        let files = fs::read_dir("/dev")?.take(FILES_MAX);
        let names = files.filter_map(|file| file.ok()?.file_name().into_string().ok());
        let mut names: Vec<String> = names.filter(|name| name.starts_with("cu.")).collect();
        names.sort();
        if names != self.names {
            // a Mac that does not tell its USB devices still has ports
            let devices: Vec<DeviceInfo> = nusb::list_devices().wait().map(Iterator::collect).unwrap_or_default();
            self.ports = names.iter().map(|name| port(name, &devices)).collect();
            self.names = names;
        }
        Ok(self.ports.clone())
    }
}

fn port(name: &str, devices: &[DeviceInfo]) -> PcPort {
    let of = |device: &DeviceInfo| mac_part(name, device.serial_number(), device.location_id()).map(str::to_owned);
    let usb = devices.iter().find_map(|device| Some(usb(device, &of(device)?)));
    PcPort {
        name: name.to_owned(),
        path: format!("/dev/{name}").into(),
        usb,
        driver: None,
    }
}

/// `device`, whose port has `part` behind its name: the number that tells its ports apart.
fn usb(device: &DeviceInfo, part: &str) -> UsbPort {
    let chain: Vec<String> = device.port_chain().iter().map(ToString::to_string).collect();
    UsbPort {
        vid: device.vendor_id(),
        pid: device.product_id(),
        maker: device.manufacturer_string().and_then(told),
        product: device.product_string().and_then(told),
        serial: device.serial_number().and_then(told),
        place: format!("{}-{}", device.bus_id(), chain.join(".")),
        interface: part.parse().ok(),
    }
}
