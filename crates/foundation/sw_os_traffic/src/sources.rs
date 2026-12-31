//! The sources of this PC, read from what the system tells everybody.

use crate::{Link, Source};

/// Most cards and buses that are listed.
#[cfg(target_os = "linux")]
const FOUND_MAX: usize = 512;

/// A source this PC has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// What the helper is asked for.
    pub source: Source,
    /// Its name as the system has it, `eth0` or `usbmon1`.
    pub name: String,
    /// What it is, in a few words.
    pub about: String,
    /// What its packets begin with; `None` where that is not known here, so it can't be captured.
    pub link: Option<Link>,
    /// Whether anything comes from it.
    pub state: State,
}

/// How a source stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// It is on.
    Up,
    /// It is off or has no cable: a capture begins, and packets come once it is on.
    Down,
    /// The system has it, but nothing to capture it with yet.
    Missing {
        /// Why, as a sentence that says what to do.
        why: &'static str,
    },
}

/// What the packets of a card of kind `hardware` begin with, by the number the kernel has for it (`ARPHRD_`).
///
/// `None` for a kind whose packets no dissector here could begin with, such as a serial line with a header of its own.
pub const fn link_of(hardware: u16) -> Option<Link> {
    match hardware {
        // Ethernet, Wi-Fi as the kernel hands it on, and loopback, which has an empty Ethernet header
        1 | 772 => Some(Link::ETHERNET),
        // a tunnel without a header: IP alone
        65_534 => Some(Link::RAW),
        280 => Some(Link::CAN_SOCKETCAN),
        // Wi-Fi in monitor mode, with radiotap in front
        803 => Some(Link::RADIOTAP),
        _ => None,
    }
}

/// Why this system has no sources; `None` where it can have some.
pub const fn why_none() -> Option<&'static str> {
    if cfg!(target_os = "linux") {
        None
    } else if cfg!(target_os = "macos") {
        Some("Not on this system: macOS captures through its BPF devices, and no safe Rust wrapper opens them.")
    } else if cfg!(target_os = "windows") {
        Some("Not on this system: Windows captures packets only through a driver that Scopewright does not bring.")
    } else {
        Some("Not on this system: a web page can't reach the network cards.")
    }
}

/// The sources of this PC by their names, cards first; empty where [`why_none`] says why.
pub fn sources() -> Vec<Found> {
    #[cfg(target_os = "linux")]
    return linux::sources_in(std::path::Path::new("/"));
    #[cfg(not(target_os = "linux"))]
    Vec::new()
}

#[cfg(target_os = "linux")]
pub use linux::sources_in;

#[cfg(target_os = "linux")]
mod linux {
    use super::{FOUND_MAX, Found, Link, Source, State, link_of};
    use crate::CardName;
    use std::fs::File;
    use std::io::Read as _;
    use std::path::Path;

    /// Most bytes read of one fact.
    const FACT_MAX: u64 = 256;

    /// The sources of a system whose folders `sys` and `dev` lie in `root`.
    pub fn sources_in(root: &Path) -> Vec<Found> {
        let mut found = cards(root);
        found.extend(buses(root));
        found
    }

    /// The names in `folder`, sorted; none where it is not there.
    fn names(folder: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let mut names: Vec<_> = entries.filter_map(|entry| entry.file_name().into_string().ok()).take(FOUND_MAX).collect();
        names.sort();
        names
    }

    /// The text of the file at `path`, without the line's end.
    fn fact(path: &Path) -> Option<String> {
        let mut text = String::new();
        File::open(path).ok()?.take(FACT_MAX).read_to_string(&mut text).ok()?;
        Some(text.trim().to_owned())
    }

    /// The network cards.
    fn cards(root: &Path) -> Vec<Found> {
        let folder = root.join("sys/class/net");
        names(&folder).into_iter().filter_map(|name| card(&folder.join(&name), name)).collect()
    }

    /// The card `name`, told of in `folder`.
    fn card(folder: &Path, name: String) -> Option<Found> {
        // the folder also has files that are no cards, which have no kind
        let hardware: u16 = fact(&folder.join("type"))?.parse().ok()?;
        let source = Source::Card(CardName::new(&name)?);
        // a virtual card says "unknown" while it is on; bit 0 of the flags says whether it was turned on
        let is_on = fact(&folder.join("flags")).and_then(|flags| u32::from_str_radix(flags.trim_start_matches("0x"), 16).ok());
        let is_down = matches!(fact(&folder.join("operstate")).as_deref(), Some("down" | "lowerlayerdown" | "notpresent"));
        let state = if is_on.is_some_and(|flags| flags & 1 == 0) || is_down {
            State::Down
        } else {
            State::Up
        };
        Some(Found {
            source,
            about: what(folder, hardware),
            name,
            link: link_of(hardware),
            state,
        })
    }

    /// What the card told of in `folder` is, with the driver of one that is a device.
    fn what(folder: &Path, hardware: u16) -> String {
        let is_wireless = ["wireless", "phy80211"].iter().any(|sign| folder.join(sign).exists());
        let is_device = folder.join("device").exists();
        let kind = match hardware {
            772 => "Loopback: what programs of this PC send each other",
            280 => "CAN bus",
            65_534 => "Tunnel",
            803 => "Wi-Fi in monitor mode",
            _ if is_wireless => "Wi-Fi",
            1 if is_device => "Ethernet",
            1 => "Virtual Ethernet",
            _ => "Another kind of card",
        };
        let driver = std::fs::read_link(folder.join("device/driver")).ok();
        match driver.as_deref().and_then(Path::file_name).and_then(|name| name.to_str()) {
            Some(driver) => format!("{kind}, driver {driver}"),
            None => kind.to_owned(),
        }
    }

    /// The USB buses.
    fn buses(root: &Path) -> Vec<Found> {
        let folder = root.join("sys/bus/usb/devices");
        let numbers = names(&folder).into_iter().filter_map(|name| name.strip_prefix("usb")?.parse::<u16>().ok());
        let mut numbers: Vec<_> = numbers.collect();
        numbers.sort_unstable();
        let bus = |number: u16| {
            let name = format!("usbmon{number}");
            let is_there = root.join("dev").join(&name).exists();
            let missing = State::Missing {
                why: "The kernel's part for USB captures is not loaded. An administrator loads the module usbmon.",
            };
            let product = fact(&folder.join(format!("usb{number}/product")));
            Found {
                source: Source::Usb(number),
                about: format!("USB bus {number}, {}", product.as_deref().unwrap_or("no name")),
                name,
                link: Some(Link::USB_LINUX),
                state: if is_there { State::Up } else { missing },
            }
        };
        numbers.into_iter().map(bus).collect()
    }
}
