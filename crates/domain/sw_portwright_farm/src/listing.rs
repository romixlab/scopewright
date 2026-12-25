//! The dongles of the farm: those the session lists, and those that left.

use std::collections::BTreeMap;
use sw_devices_api::{DeviceInfoOwned, DeviceState};
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// Most dongles the farm shows; the session lists no more.
pub const FARM_MAX: Count<Item, u32> = Count::new(64);

/// The product a Portwright names itself.
const PRODUCT: &str = "portwright";
/// How the name of its API starts, whatever the product is called.
const API: &str = "portwright_api@";

/// The computer a dongle sits on, this one first.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Host {
    /// The computer of the session.
    Here,
    /// Another one, by the name or the address it is reached at.
    Network(String),
}

/// Where the session stands with a dongle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presence {
    /// Found, not connected.
    Found,
    /// Connected.
    Open,
    /// Another program has it: its name, where the hub says one.
    Busy(Option<String>),
    /// It left at this time of the window's clock.
    Gone(Millis<u64>),
}

/// One dongle, as the session lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dongle {
    /// What the hub knows it by: the same after it was unplugged and plugged in again.
    pub key: String,
    /// The role it has, or had when it left.
    pub role: Option<String>,
    /// The project's label of it.
    pub label: Option<String>,
    /// Its serial number.
    pub serial: String,
    /// The computer it sits on.
    pub host: Host,
    /// Where it is plugged in there.
    pub location: String,
    /// Where the session stands with it.
    pub presence: Presence,
}

impl Dongle {
    /// The dongle `info` describes, left at `now` if it is gone; `None` for another kind of device.
    fn of(info: DeviceInfoOwned, now: Millis<u64>) -> Option<Self> {
        if info.product.as_str() != PRODUCT && !info.api.as_str().starts_with(API) {
            return None;
        }
        let key = info.key.0.as_str().to_owned();
        let location = info.location.as_str().to_owned();
        Some(Self {
            host: host(&key, &location),
            key,
            role: info.role.map(|role| role.0.as_str().to_owned()),
            label: info.label.map(|label| label.as_str().to_owned()),
            serial: info.serial.as_str().to_owned(),
            location,
            presence: match info.state {
                // a state of a newer session is one this app cannot use
                DeviceState::Present | DeviceState::Unknown(_) => Presence::Found,
                DeviceState::Open => Presence::Open,
                DeviceState::Busy => Presence::Busy(info.holder.map(|holder| holder.as_str().to_owned())),
                DeviceState::Gone => Presence::Gone(now),
            },
        })
    }

    /// Its name on a tile: the role, or the serial number while it has none.
    pub fn name(&self) -> &str {
        self.role.as_deref().unwrap_or(&self.serial)
    }

    /// Whether it left.
    pub fn is_gone(&self) -> bool {
        matches!(self.presence, Presence::Gone(_))
    }
}

/// The computer of the device `key` at `location`.
fn host(key: &str, location: &str) -> Host {
    let Some(instance) = key.strip_prefix("lan:") else {
        return Host::Here;
    };
    let address = location.split_once("://").map(|(_, rest)| rest.split('/').next().unwrap_or(rest));
    let named = address.map(|address| match address.rsplit_once(':') {
        // the colons of a bare IPv6 address are its own
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) && (host.ends_with(']') || !host.contains(':')) => host,
        _ => address,
    });
    Host::Network(named.filter(|name| !name.is_empty()).unwrap_or(instance).to_owned())
}

/// What orders names people number: `pw2` before `pw10`.
fn natural(name: &str) -> (String, u64, String) {
    let digits = name.bytes().rev().take_while(u8::is_ascii_digit).count();
    let (word, number) = name.split_at(name.len() - digits);
    (word.to_lowercase(), number.parse().unwrap_or(u64::MAX), name.to_owned())
}

/// The dongles of the farm by their keys.
#[derive(Debug, Clone, Default)]
pub struct Listing {
    dongles: BTreeMap<String, Dongle>,
}

impl Listing {
    /// Takes the devices the session lists at `now`. A dongle it no longer lists left: it stays with its last role
    /// until [`Self::forget`].
    pub fn take(&mut self, devices: impl IntoIterator<Item = DeviceInfoOwned>, now: Millis<u64>) {
        let listed = devices.into_iter().filter_map(|info| Dongle::of(info, now));
        let mut before = std::mem::take(&mut self.dongles);
        for mut dongle in listed {
            if let Some(known) = before.remove(&dongle.key)
                && dongle.is_gone()
            {
                if known.is_gone() {
                    dongle.presence = known.presence;
                }
                dongle.role = dongle.role.or(known.role);
            }
            self.dongles.insert(dongle.key.clone(), dongle);
        }
        for (key, mut dongle) in before {
            if !dongle.is_gone() {
                dongle.presence = Presence::Gone(now);
            }
            self.dongles.insert(key, dongle);
        }
        self.keep_most();
    }

    /// Leaves out the dongles that left first while there are more than [`FARM_MAX`].
    fn keep_most(&mut self) {
        let max = usize::try_from(FARM_MAX.get()).unwrap_or(usize::MAX);
        while self.dongles.len() > max {
            let left = self.dongles.values().filter_map(|dongle| match dongle.presence {
                Presence::Gone(at) => Some((at, dongle.key.clone())),
                _ => None,
            });
            let Some((_, first)) = left.min() else { return };
            self.dongles.remove(&first);
        }
    }

    /// Leaves out the dongles that left `host`; they come back when they are plugged in again.
    pub fn forget(&mut self, host: &Host) {
        self.dongles.retain(|_, dongle| !dongle.is_gone() || dongle.host != *host);
    }

    /// The dongle of `key`.
    pub fn get(&self, key: &str) -> Option<&Dongle> {
        self.dongles.get(key)
    }

    /// Every dongle in the order of the tiles: by computer, then by name. A dongle keeps its place while its role
    /// stays.
    pub fn in_order(&self) -> Vec<&Dongle> {
        let mut dongles: Vec<_> = self.dongles.values().collect();
        dongles.sort_by_cached_key(|dongle| (dongle.host.clone(), natural(dongle.name()), dongle.key.clone()));
        dongles
    }
}
