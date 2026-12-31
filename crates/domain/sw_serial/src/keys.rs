//! What a serial port is known by, so that it comes back under its role: the serial number of its USB device, else the
//! place it is plugged into, else the system's name.

use crate::list::{PcPort, UsbPort};
use std::collections::BTreeMap;
use sw_api::sw_devices_api::SERIAL_KEY_PREFIX;

/// The key of each port listed last, by the system's name.
#[derive(Debug, Default)]
pub(crate) struct Keys(BTreeMap<String, Given>);

/// The key a port has.
#[derive(Debug, Clone)]
struct Given {
    /// What its identity alone gives.
    own: String,
    /// The key: its own, unless another port had that first.
    key: String,
}

impl Keys {
    /// The key of each of `ports`, in their order. A port still there keeps its key. Of two that tell the same serial
    /// number, as cheap adapters do, the one listed first has it and the other is known by its place.
    pub(crate) fn give(&mut self, ports: &[PcPort]) -> Vec<String> {
        let mut given: BTreeMap<String, Given> = BTreeMap::new();
        for port in ports {
            let own = own_key(port);
            if let Some(kept) = self.0.get(&port.name).filter(|kept| kept.own == own) {
                given.insert(port.name.clone(), kept.clone());
            }
        }
        for port in ports {
            if given.contains_key(&port.name) {
                continue;
            }
            let own = own_key(port);
            let is_free = |key: &String| !given.values().any(|other| &other.key == key);
            let by_place = port.usb.as_ref().map(|usb| format!("{own}@{}", usb.place));
            let choices = [Some(own.clone()), by_place, Some(format!("{own}@{}", port.name))];
            let key = choices.into_iter().flatten().find(is_free);
            let key = key.unwrap_or_else(|| unreachable!("no two ports of a system share its name"));
            given.insert(port.name.clone(), Given { own, key });
        }
        let keys = ports.iter().map(|port| given[&port.name].key.clone()).collect();
        self.0 = given;
        keys
    }
}

/// The key `port` has when no other port has the same.
fn own_key(port: &PcPort) -> String {
    let Some(usb) = &port.usb else {
        return format!("{SERIAL_KEY_PREFIX}{}", port.name);
    };
    let part = nth(usb);
    match &usb.serial {
        Some(serial) => format!("{SERIAL_KEY_PREFIX}{:04x}:{:04x}:{serial}{part}", usb.vid, usb.pid),
        None => format!("{SERIAL_KEY_PREFIX}usb-{}{part}", usb.place),
    }
}

/// The serial number `port` is listed with, which a role is pinned to: a port without one tells its place.
pub(crate) fn serial_of(port: &PcPort) -> String {
    let Some(usb) = &port.usb else { return port.name.clone() };
    let part = nth(usb);
    match &usb.serial {
        Some(serial) => format!("{serial}{part}"),
        None => format!("usb {}{part}", usb.place),
    }
}

/// ":1" for a port on another interface of its USB device than the first, as the second of a two-port adapter is.
fn nth(usb: &UsbPort) -> String {
    usb.interface.filter(|nth| *nth > 0).map(|nth| format!(":{nth}")).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(name: &str, serial: Option<&str>, place: &str, interface: u8) -> PcPort {
        let usb = UsbPort {
            vid: 0x0403,
            pid: 0x6010,
            maker: None,
            product: None,
            serial: serial.map(str::to_owned),
            place: place.to_owned(),
            interface: Some(interface),
        };
        PcPort {
            name: name.to_owned(),
            path: format!("/dev/{name}").into(),
            usb: Some(usb),
            driver: None,
        }
    }

    #[test]
    fn a_port_is_known_by_its_serial_number_wherever_it_is_plugged_in() {
        let mut keys = Keys::default();
        let before = keys.give(&[port("ttyUSB0", Some("A1"), "3-1", 0), port("ttyUSB1", Some("A1"), "3-1", 1)]);
        assert_eq!(before, ["serial:0403:6010:A1", "serial:0403:6010:A1:1"]);
        assert!(keys.give(&[]).is_empty());
        assert_eq!(keys.give(&[port("ttyUSB4", Some("A1"), "1-2.3", 0)]), ["serial:0403:6010:A1"]);
    }

    #[test]
    fn a_port_without_a_serial_number_is_known_by_its_place() {
        let mut keys = Keys::default();
        assert_eq!(keys.give(&[port("ttyUSB0", None, "3-1.2", 0)]), ["serial:usb-3-1.2"]);
        assert_eq!(
            keys.give(&[port("ttyUSB0", None, "3-1.4", 0)]),
            ["serial:usb-3-1.4"],
            "another place is another port"
        );
    }

    #[test]
    fn two_ports_with_one_serial_number_stay_apart() {
        let (a, b) = (port("ttyUSB0", Some("0001"), "3-1", 0), port("ttyUSB1", Some("0001"), "3-2", 0));
        let mut keys = Keys::default();
        let both = keys.give(&[a.clone(), b.clone()]);
        assert_eq!(both, ["serial:0403:6010:0001", "serial:0403:6010:0001@3-2"]);
        assert_eq!(keys.give(std::slice::from_ref(&b)), [both[1].clone()], "the one still there keeps its key");
        assert_eq!(keys.give(&[a, b]), both);
    }

    #[test]
    fn a_built_in_port_is_known_by_its_name() {
        let port = PcPort {
            name: "ttyS4".to_owned(),
            path: "/dev/ttyS4".into(),
            usb: None,
            driver: None,
        };
        assert_eq!(
            (serial_of(&port), Keys::default().give(&[port])),
            ("ttyS4".to_owned(), vec!["serial:ttyS4".to_owned()])
        );
    }
}
