//! The sources of a made system.

use std::fs;
use std::path::Path;
use sw_os_traffic::{Found, Link, State, sources_in};

/// Writes the file `path` in `root`.
fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    fs::write(path, text).expect("written");
}

/// Adds the card `name` of the kind `hardware`.
fn card(root: &Path, (name, hardware): (&str, u16), (state, flags): (&str, &str)) {
    for (fact, text) in [("type", hardware.to_string().as_str()), ("operstate", state), ("flags", flags)] {
        put(root, &format!("sys/class/net/{name}/{fact}"), &format!("{text}\n"));
    }
}

#[test]
fn cards_and_buses_are_listed_with_their_state_and_kind() {
    let root = tempfile::tempdir().expect("a folder");
    let root = root.path();
    card(root, ("lo", 772), ("unknown", "0x9"));
    card(root, ("eth0", 1), ("up", "0x1003"));
    put(root, "sys/class/net/eth0/device/driver-of", "");
    std::os::unix::fs::symlink("/drivers/r8169", root.join("sys/class/net/eth0/device/driver")).expect("a link");
    card(root, ("wlan0", 1), ("down", "0x1003"));
    put(root, "sys/class/net/wlan0/wireless/x", "");
    card(root, ("can0", 280), ("down", "0x80"));
    card(root, ("tun0", 65_534), ("unknown", "0x1090"));
    card(root, ("ppp0", 512), ("unknown", "0x1091"));
    put(root, "sys/class/net/bonding_masters", "");
    put(root, "sys/bus/usb/devices/usb1/product", "xHCI Host Controller\n");
    put(root, "sys/bus/usb/devices/usb10/product", "xHCI Host Controller\n");
    put(root, "sys/bus/usb/devices/1-1/product", "A mouse\n");
    put(root, "dev/usbmon1", "");

    let found = sources_in(root);
    let told: Vec<_> = found
        .iter()
        .map(|Found { name, about, link, state, .. }| (name.as_str(), about.as_str(), *link, *state))
        .collect();
    let ethernet = Some(Link::ETHERNET);
    assert_eq!(
        told.get(..7).expect("six cards and a bus"),
        [
            ("can0", "CAN bus", Some(Link::CAN_SOCKETCAN), State::Down),
            ("eth0", "Ethernet, driver r8169", ethernet, State::Up),
            ("lo", "Loopback: what programs of this PC send each other", ethernet, State::Up),
            ("ppp0", "Another kind of card", None, State::Up),
            ("tun0", "Tunnel", Some(Link::RAW), State::Down),
            ("wlan0", "Wi-Fi", ethernet, State::Down),
            ("usbmon1", "USB bus 1, xHCI Host Controller", Some(Link::USB_LINUX), State::Up),
        ]
    );
    let last = found.last().expect("the second bus");
    assert_eq!((last.name.as_str(), found.len()), ("usbmon10", 8));
    assert!(matches!(last.state, State::Missing { why } if why.contains("usbmon")), "{:?}", last.state);
}

#[test]
fn a_system_that_tells_nothing_has_no_sources() {
    let root = tempfile::tempdir().expect("a folder");
    assert_eq!(sources_in(root.path()), []);
}
