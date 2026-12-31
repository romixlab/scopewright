//! The serial ports of a Linux PC, read from `/sys/class/tty`: no port is opened for it.

use super::{PcPort, UsbPort, told};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::{fs, io};
use ww_si::Count;
use ww_si::units::Byte;

/// The most terminals of the system looked at; most of them are no serial ports.
const TERMINALS_MAX: usize = 4_096;

/// How far up a port's devices its USB device is looked for.
const LEVELS_MAX: usize = 8;

/// The most of one attribute that is read.
const ATTRIBUTE_MAX: Count<Byte, u64> = Count::new(256);

/// Reads the ports of the system whose device files are in `dev` and which tells of them in `sys`.
#[derive(Debug)]
pub(super) struct Ports {
    sys: PathBuf,
    dev: PathBuf,
}

impl Default for Ports {
    fn default() -> Self {
        Self { sys: "/sys/class/tty".into(), dev: "/dev".into() }
    }
}

impl Ports {
    pub(super) fn ports(&self) -> io::Result<Vec<PcPort>> {
        let mut ports = Vec::new();
        for entry in fs::read_dir(&self.sys)?.take(TERMINALS_MAX) {
            // one unplugged meanwhile is no port
            let Ok(entry) = entry else { continue };
            if let Some(port) = entry.file_name().to_str().and_then(|name| self.port(name)) {
                ports.push(port);
            }
        }
        ports.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(ports)
    }

    /// The terminal `name` as a serial port; `None` when it is none.
    fn port(&self, name: &str) -> Option<PcPort> {
        let terminal = self.sys.join(name);
        // consoles and pseudo-terminals have no device
        let device = fs::canonicalize(terminal.join("device")).ok()?;
        // the kernel names more built-in ports than there are; type 0 is one with no hardware
        if attribute(&terminal, "type").as_deref() == Some("0") {
            return None;
        }
        let driver = fs::canonicalize(device.join("driver")).ok();
        Some(PcPort {
            name: name.to_owned(),
            path: self.dev.join(name),
            usb: usb_of(&device),
            driver: driver.and_then(|driver| told(driver.file_name()?.to_str()?)),
        })
    }
}

/// The USB device `device` is a part of.
fn usb_of(device: &Path) -> Option<UsbPort> {
    let mut interface = None;
    for level in device.ancestors().take(LEVELS_MAX) {
        if let Some(number) = attribute(level, "bInterfaceNumber") {
            interface = u8::from_str_radix(&number, 16).ok();
        }
        if let Some(vid) = attribute(level, "idVendor") {
            return Some(UsbPort {
                vid: u16::from_str_radix(&vid, 16).ok()?,
                pid: u16::from_str_radix(&attribute(level, "idProduct")?, 16).ok()?,
                maker: attribute(level, "manufacturer"),
                product: attribute(level, "product"),
                serial: attribute(level, "serial"),
                place: level.file_name()?.to_str()?.to_owned(),
                interface,
            });
        }
    }
    None
}

/// The attribute `name` of `level`, `None` when it has none or an empty one.
fn attribute(level: &Path, name: &str) -> Option<String> {
    let mut bytes = Vec::new();
    fs::File::open(level.join(name)).ok()?.take(ATTRIBUTE_MAX.get()).read_to_end(&mut bytes).ok()?;
    told(&String::from_utf8_lossy(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn write(folder: &Path, attributes: &[(&str, &str)]) {
        fs::create_dir_all(folder).expect("made");
        for (name, text) in attributes {
            fs::write(folder.join(name), format!("{text}\n")).expect("written");
        }
    }

    #[test]
    fn ports_are_told_by_what_their_usb_device_says() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let (sys, devices) = (root.path().join("class"), root.path().join("devices"));
        let usb = devices.join("3-1.2");
        write(
            &usb,
            &[
                ("idVendor", "0403"),
                ("idProduct", "6010"),
                ("manufacturer", "FTDI"),
                ("product", "Dual RS232"),
                ("serial", " "),
            ],
        );
        let port = usb.join("3-1.2:1.1/ttyUSB1");
        write(&port, &[]);
        write(&usb.join("3-1.2:1.1"), &[("bInterfaceNumber", "01")]);
        let driver = root.path().join("drivers/ftdi_sio");
        write(&driver, &[]);
        symlink(&driver, port.join("driver")).expect("linked");
        write(&devices.join("serial8250"), &[]);
        for (name, device, kind) in [
            ("ttyUSB1", &port, None),
            ("ttyS0", &devices.join("serial8250"), Some("4")),
            ("ttyS9", &devices.join("serial8250"), Some("0")),
        ] {
            write(&sys.join(name), kind.map(|kind| ("type", kind)).as_slice());
            symlink(device, sys.join(name).join("device")).expect("linked");
        }
        write(&sys.join("tty1"), &[]);

        let ports = Ports { sys, dev: "/dev".into() }.ports().expect("listed");
        let names: Vec<&str> = ports.iter().map(|port| port.name.as_str()).collect();
        assert_eq!(names, ["ttyS0", "ttyUSB1"], "a console and a port without hardware are left out");
        assert_eq!(ports[0].usb, None);
        let told = UsbPort {
            vid: 0x0403,
            pid: 0x6010,
            maker: Some("FTDI".to_owned()),
            product: Some("Dual RS232".to_owned()),
            serial: None,
            place: "3-1.2".to_owned(),
            interface: Some(1),
        };
        assert_eq!(ports[1].usb, Some(told));
        assert_eq!((ports[1].driver.as_deref(), ports[1].path.to_str()), (Some("ftdi_sio"), Some("/dev/ttyUSB1")));
    }
}
