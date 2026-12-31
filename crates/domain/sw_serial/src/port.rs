//! The serial ports beside another port's devices: listed, followed as they are plugged, opened and closed.

use crate::keys::{Keys, serial_of};
use crate::list::{PcPort, PortSystem, UsbPort};
use crate::marks;
use crate::serve::Served;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use sw_api::sw_api_types::PRODUCT_MAX;
use sw_api::sw_devices_api::{FIRMWARE_MAX, LOCATION_MAX, REASON_MAX, SERIAL_KEY_PREFIX};
use sw_devices::beside::{self, Beside, Heard, clipped};
use sw_devices::{
    ArmRefused, ArmedLevel, DemoDevice, DemoPlug, Follower, Found, HubPort, Listing, MoveRefusal, OwnValues, PortError, Presence, Route,
    Serial, SoundInput,
};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::slot::MountBackend;

/// The most serial ports of a PC listed: one with more lists the first ones by name.
pub const SERIAL_PORTS_MAX: usize = 32;

/// The most ports whose settings are kept while they are closed.
const KEPT_MAX: usize = 64;

/// How often the ports are looked at: no system tells every plug and unplug without native code.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// What the roles of serial ports are named from: "serial0", "serial1".
const SHORT_NAME: &str = "serial";

/// The devices of another port, and the serial ports of a PC beside them (UART-4).
///
/// A port keeps its line settings and the levels of DTR and RTS while the app runs, so they survive a close and an
/// unplug. It has no light to blink and never moves into the hub.
pub struct SerialPorts<S> {
    shared: Arc<Shared<S>>,
}

/// What the port, the thread that looks and the follower of the other port share.
struct Shared<S> {
    inner: Arc<dyn HubPort>,
    heard: Heard,
    /// Locked while the system is asked.
    system: Mutex<(S, Keys)>,
    held: Mutex<Held>,
}

/// The ports as they were seen last.
#[derive(Default)]
struct Held {
    /// The ports there are, by key.
    ports: BTreeMap<String, PcPort>,
    state: Serial,
    /// The servers of the ports opened once, by key.
    served: BTreeMap<String, Arc<Served>>,
    /// The keys of the devices open now.
    open: BTreeSet<String>,
}

impl<S: PortSystem> SerialPorts<S> {
    /// The devices of `inner` with the serial ports of `system`, none until [Self::relist] or [Self::follow_plugging].
    pub fn new(inner: Arc<dyn HubPort>, system: S) -> Self {
        Self {
            shared: Arc::new(Shared {
                inner,
                heard: Heard::default(),
                system: Mutex::new((system, Keys::default())),
                held: Mutex::default(),
            }),
        }
    }

    /// Lists the ports now and about every second, on a thread that ends with this port.
    ///
    /// # Errors
    ///
    /// When the thread did not start.
    pub fn follow_plugging(self) -> io::Result<Self> {
        let shared = Arc::downgrade(&self.shared);
        std::thread::Builder::new().name("serial-list".to_owned()).spawn(move || {
            while let Some(shared) = shared.upgrade() {
                shared.look();
                drop(shared);
                std::thread::sleep(LOOK_EVERY);
            }
        })?;
        Ok(self)
    }

    /// Lists the ports anew, and tells the followers when they changed.
    pub fn relist(&self) {
        self.shared.look();
    }

    /// Whether `key` is one of a serial port.
    fn is_own(key: &str) -> bool {
        key.starts_with(SERIAL_KEY_PREFIX)
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while the serial ports were held poisoned them")
}

impl<S: PortSystem> Shared<S> {
    /// Asks the system for its ports, and tells what changed.
    fn look(&self) {
        let (ports, state) = self.ask();
        let mut held = locked(&self.held);
        let is_changed = held.ports != ports || held.state != state;
        if let Serial::Off(why) = &state
            && held.state != state
        {
            marks::not_listed(why);
        }
        (held.ports, held.state) = (ports, state);
        held.place();
        drop(held);
        if is_changed {
            beside::tell(self);
        }
    }

    /// The system's ports by key, and whether it told them.
    fn ask(&self) -> (BTreeMap<String, PcPort>, Serial) {
        let mut asked = locked(&self.system);
        let (system, keys) = &mut *asked;
        match system.ports() {
            Ok(mut ports) => {
                ports.truncate(SERIAL_PORTS_MAX);
                let keys = keys.give(&ports);
                (keys.into_iter().zip(ports).collect(), Serial::Listed)
            }
            Err(error) => (BTreeMap::new(), Serial::Off(clipped::<REASON_MAX>(&error.to_string()))),
        }
    }

    /// The server of the port of `key`, noted as open; `None` when there is no such port.
    fn opened(&self, key: &str) -> Option<Arc<Served>> {
        let mut held = locked(&self.held);
        if !held.ports.contains_key(key) {
            return None;
        }
        held.open.insert(key.to_owned());
        held.make_room();
        let served = Arc::clone(held.served.entry(key.to_owned()).or_insert_with(|| Arc::new(Served::new())));
        held.place();
        Some(served)
    }

    /// Closes the port of `key`.
    fn closed(&self, key: &str) {
        let mut held = locked(&self.held);
        if held.open.remove(key)
            && let Some(served) = held.served.get(key)
        {
            served.port.close();
        }
    }
}

impl Held {
    /// Tells each server where its port is now, or that it is not plugged in.
    fn place(&self) {
        for (key, served) in &self.served {
            let place = self.ports.get(key).map(|port| (port.name.clone(), port.path.clone()));
            let is_there = place.is_some();
            served.port.is_at(place);
            if !is_there {
                served.port.close();
            }
            served.is_there(is_there);
        }
    }

    /// Forgets a closed port's settings when many are kept.
    fn make_room(&mut self) {
        if self.served.len() >= KEPT_MAX
            && let Some(key) = self.served.keys().find(|key| !self.open.contains(*key)).cloned()
        {
            self.served.remove(&key);
        }
    }
}

impl<S: PortSystem> Beside for Shared<S> {
    fn inner(&self) -> &Arc<dyn HubPort> {
        &self.inner
    }

    fn heard(&self) -> &Heard {
        &self.heard
    }

    fn merged(&self, mut merged: Listing) -> Listing {
        let held = locked(&self.held);
        let ports = held.ports.iter().map(|(key, port)| found((key, port), held.open.contains(key), &merged.found));
        let ports: Vec<Found> = ports.collect();
        merged.found.extend(ports);
        merged.found.sort_by(|a, b| a.key.cmp(&b.key));
        merged.sources.serial = held.state.clone();
        merged
    }
}

/// A port as a device: what its USB device says as the product, and where it is and what the system calls it as the
/// place; with the one of `others` it belongs to.
fn found((key, port): (&str, &PcPort), is_open: bool, others: &[Found]) -> Found {
    let mut location = match &port.usb {
        Some(usb) => format!("usb {} {}", usb.place, port.name),
        None => port.name.clone(),
    };
    if let Some(whole) = port.usb.as_ref().and_then(|usb| others.iter().find(|other| is_of(usb, other))) {
        location.push_str(&format!(", part of {} {}", whole.product, whole.serial));
    }
    Found {
        key: key.to_owned(),
        product: clipped::<PRODUCT_MAX>(&product(port)),
        short_name: Some(SHORT_NAME.to_owned()),
        board: None,
        serial: serial_of(port),
        api: Some(concat!(env!("CARGO_PKG_NAME"), "@", env!("CARGO_PKG_VERSION")).to_owned()),
        presence: if is_open { Presence::Open } else { Presence::Present },
        location: Some(clipped::<LOCATION_MAX>(&location)),
        firmware: port.driver.as_ref().map(|driver| clipped::<FIRMWARE_MAX>(&format!("driver {driver}"))),
        route: is_open.then_some(Route::Direct),
        holder: None,
    }
}

/// What a person knows the port by: the maker and the product, once each.
fn product(port: &PcPort) -> String {
    let Some(usb) = &port.usb else { return "Serial port".to_owned() };
    match (&usb.maker, &usb.product) {
        (Some(maker), Some(product)) if !product.to_lowercase().starts_with(&maker.to_lowercase()) => format!("{maker} {product}"),
        (_, Some(product)) => product.clone(),
        (Some(maker), None) => format!("{maker} serial port"),
        (None, None) => format!("USB serial port {:04x}:{:04x}", usb.vid, usb.pid),
    }
}

/// Whether the port of `usb` is a part of the USB device `other`.
fn is_of(usb: &UsbPort, other: &Found) -> bool {
    let Some(ids) = other.key.strip_prefix("usb:") else { return false };
    let own = format!("{:04x}:{:04x}:", usb.vid, usb.pid);
    let Some(serial) = ids.strip_prefix(&own) else { return false };
    match &usb.serial {
        // the key of one interface of several has its number behind the serial number
        Some(own) => serial.strip_prefix(own.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with(':')),
        None => other.location.as_ref().is_some_and(|at| at.split_whitespace().nth(1) == Some(&usb.place)),
    }
}

impl<S: PortSystem> HubPort for SerialPorts<S> {
    fn devices(&self) -> BoxFuture<'_, Result<Listing, PortError>> {
        Box::pin(async { Ok(self.shared.merged(self.shared.inner.devices().await?)) })
    }

    fn follow(&self, follower: Follower) {
        beside::follow(&self.shared, follower);
    }

    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        if !Self::is_own(key) {
            return self.shared.inner.open(key);
        }
        Box::pin(async move {
            let served = self.shared.opened(key).ok_or(PortError::UnknownDevice)?;
            beside::tell(self.shared.as_ref());
            Ok(served as Arc<dyn MountBackend>)
        })
    }

    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        if !Self::is_own(key) {
            return self.shared.inner.close(key);
        }
        Box::pin(async move {
            self.shared.closed(key);
            beside::tell(self.shared.as_ref());
            Ok(())
        })
    }

    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        if !Self::is_own(key) {
            return self.shared.inner.identify(key);
        }
        let refusal = Error::unimplemented("a serial port has no light to blink");
        Box::pin(core::future::ready(Err(PortError::Hub(refusal))))
    }

    fn move_to<'a>(&'a self, key: &'a str, to: Route) -> BoxFuture<'a, Result<(), PortError>> {
        if !Self::is_own(key) {
            return self.shared.inner.move_to(key, to);
        }
        let stayed = PortError::Move {
            refusal: MoveRefusal::Stayed,
            reason: "a serial port of this PC is opened by this app alone".to_owned(),
        };
        Box::pin(core::future::ready(if to == Route::Direct { Ok(()) } else { Err(stayed) }))
    }

    fn arm(&self, key: &str, level: &[u32]) -> BoxFuture<'static, Result<ArmedLevel, ArmRefused>> {
        self.shared.inner.arm(key, level)
    }

    fn own_values(&self, key: &str, property: &[u32]) -> Result<OwnValues, String> {
        self.shared.inner.own_values(key, property)
    }

    fn slot(&self, key: &str, path: &[u32]) -> BoxFuture<'static, Result<Arc<dyn MountBackend>, PortError>> {
        self.shared.inner.slot(key, path)
    }

    fn discover(&self) -> BoxFuture<'_, Result<(), PortError>> {
        self.shared.inner.discover()
    }

    fn sound(&self, key: &str) -> Option<Arc<dyn SoundInput>> {
        self.shared.inner.sound(key)
    }

    fn sound_endpoints(&self) -> Vec<eventfull_audio_in::EndpointOwned> {
        self.shared.inner.sound_endpoints()
    }

    fn plug_demo(&self) -> BoxFuture<'_, Result<Option<DemoPlug>, Error>> {
        self.shared.inner.plug_demo()
    }

    fn demo_apart(&self) -> BoxFuture<'_, Result<Option<Arc<dyn DemoDevice>>, Error>> {
        self.shared.inner.demo_apart()
    }
}
