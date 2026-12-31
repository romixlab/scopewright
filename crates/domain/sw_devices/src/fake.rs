//! A hub in memory: the devices a test plugs in, and what it asked of them.

use crate::port::{
    FirmwareMismatch, Follower, Found, HubPort, Listing, MoveRefusal, PortError, Presence, Route, Serial, Sound, Sources, unknown_route,
};
use std::sync::{Arc, Mutex, MutexGuard};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::slot::MountBackend;

/// A device plugged into the [FakeHub].
struct Plugged {
    found: Found,
    api: Arc<dyn MountBackend>,
    /// Why a move of it is refused, while it is.
    refused: Option<(MoveRefusal, String)>,
    /// What its firmware speaks differently from this app, while it does.
    mismatch: Option<FirmwareMismatch>,
    /// What fills its mount slots, by their paths.
    slots: Vec<(Vec<u32>, Arc<dyn MountBackend>)>,
}

/// What the [FakeHub] holds.
struct State {
    sources: Sources,
    /// The devices cannot be read.
    failing: bool,
    devices: Vec<Plugged>,
    identified: Vec<String>,
    followers: Vec<Follower>,
}

impl State {
    /// The listing, `None` while the devices cannot be read.
    fn listing(&self) -> Option<Listing> {
        let mut found: Vec<Found> = self.devices.iter().map(|plugged| plugged.found.clone()).collect();
        found.sort_by(|a, b| a.key.cmp(&b.key));
        (!self.failing).then_some(Listing { found, sources: self.sources.clone() })
    }
}

/// The devices of a PC in memory, as the hub and the direct sources find them.
///
/// It lists the devices a test plugs in and serves each one's API when opened. A plugged device is listed whether the
/// hub runs or not, as a USB device is.
pub struct FakeHub {
    state: Mutex<State>,
}

impl Default for FakeHub {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeHub {
    /// A running hub that finds nothing; every source but debug probes is on.
    #[must_use]
    pub fn new() -> Self {
        let sources = Sources {
            hub: true,
            usb: true,
            lan: true,
            in_process: true,
            rtt: false,
            discover: false,
            sound: Sound::Unsearched,
            serial: Serial::Unsearched,
        };
        let state = State {
            sources,
            failing: false,
            devices: Vec::new(),
            identified: Vec::new(),
            followers: Vec::new(),
        };
        Self { state: Mutex::new(state) }
    }

    /// Plugs in a device of `product` and `serial` that serves `api` and declares no short name, in place of one of the
    /// same key; its key is `usb:1209:0001:<serial>`.
    pub fn plug(&self, product: &str, serial: &str, api: Arc<dyn MountBackend>) -> String {
        self.plug_named(product, None, serial, api)
    }

    /// Plugs in a device as [Self::plug] does, whose API declares `short_name`.
    pub fn plug_named(&self, product: &str, short_name: Option<&str>, serial: &str, api: Arc<dyn MountBackend>) -> String {
        let key = format!("usb:1209:0001:{serial}");
        let found = Found {
            key: key.clone(),
            product: product.to_owned(),
            short_name: short_name.map(str::to_owned),
            board: None,
            serial: serial.to_owned(),
            api: Some(format!("{product}_api@0.1.0")),
            presence: Presence::Present,
            location: Some("usb 3-1".to_owned()),
            firmware: None,
            route: None,
            holder: None,
        };
        let mut state = self.state();
        state.devices.retain(|plugged| plugged.found.key != key);
        state.devices.push(Plugged { found, api, refused: None, mismatch: None, slots: Vec::new() });
        drop(state);
        self.tell();
        key
    }

    /// Has `slot` in the mount slot at `path`, ids from the root of its API, of the device of `key`: what the slot holds is
    /// what is loaded there.
    pub fn fill_slot(&self, key: &str, path: &[u32], slot: Arc<dyn MountBackend>) {
        for plugged in &mut self.state().devices {
            if plugged.found.key == key {
                plugged.slots.retain(|(at, _)| at != path);
                plugged.slots.push((path.to_vec(), slot.clone()));
            }
        }
    }

    /// Unplugs the device of `key`: the hub lists it as gone.
    pub fn unplug(&self, key: &str) {
        for plugged in &mut self.state().devices {
            if plugged.found.key == key {
                plugged.found.presence = Presence::Gone;
                plugged.found.route = None;
            }
        }
        self.tell();
    }

    /// Has the device of `key` at `location` from now on: "usb 3-2".
    pub fn move_to_port(&self, key: &str, location: &str) {
        for plugged in &mut self.state().devices {
            if plugged.found.key == key {
                plugged.found.location = Some(location.to_owned());
            }
        }
        self.tell();
    }

    /// Lets the program `holder` hold the device of `key` itself.
    pub fn hold(&self, key: &str, holder: &str) {
        for plugged in &mut self.state().devices {
            if plugged.found.key == key {
                plugged.found.presence = Presence::Busy;
                plugged.found.route = Some(Route::Direct);
                plugged.found.holder = Some(holder.to_owned());
            }
        }
        self.tell();
    }

    /// Refuses each move of the device of `key` for `refusal` and `reason`, or lets it move again.
    pub fn refuse_moves(&self, key: &str, refused: Option<(MoveRefusal, &str)>) {
        for plugged in &mut self.state().devices {
            if plugged.found.key == key {
                plugged.refused = refused.map(|(refusal, reason)| (refusal, reason.to_owned()));
            }
        }
    }

    /// Gives the device of `key` firmware this app cannot talk to, or firmware it can: it is opened and blinked only
    /// with the latter.
    pub fn set_mismatch(&self, key: &str, mismatch: Option<FirmwareMismatch>) {
        for plugged in &mut self.state().devices {
            if plugged.found.key == key {
                plugged.mismatch = mismatch;
            }
        }
    }

    /// Stops or starts the hub; its followers hear the sources change, the devices stay listed.
    pub fn set_running(&self, running: bool) {
        self.state().sources.hub = running;
        self.tell();
    }

    /// Leaves the LAN unsearched until [HubPort::discover] is called, as on Windows; its followers hear the sources
    /// change.
    pub fn wait_for_discover(&self) {
        let mut state = self.state();
        state.sources.lan = false;
        state.sources.discover = true;
        drop(state);
        self.tell();
    }

    /// Makes the devices unreadable, or readable again; its followers hear `None`, or the listing.
    pub fn set_failing(&self, failing: bool) {
        self.state().failing = failing;
        self.tell();
    }

    /// The keys of the devices blinked, in order.
    #[must_use]
    pub fn identified(&self) -> Vec<String> {
        self.state().identified.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("a panic while the fake hub was held poisoned it")
    }

    /// Gives the listing to every follower, or that it cannot be read, the hub's state free for what a follower asks
    /// back.
    fn tell(&self) {
        let (listing, followers) = {
            let state = self.state();
            (state.listing(), state.followers.clone())
        };
        for follower in followers {
            follower(listing.as_ref());
        }
    }

    /// Runs `act` on the device of `key`.
    fn with<T>(&self, key: &str, act: impl FnOnce(&mut State, usize) -> T) -> Result<T, PortError> {
        let mut state = self.state();
        let at = state
            .devices
            .iter()
            .position(|plugged| plugged.found.key == key && plugged.found.presence != Presence::Gone);
        let at = at.ok_or(PortError::UnknownDevice)?;
        Ok(act(&mut state, at))
    }
}

impl HubPort for FakeHub {
    fn devices(&self) -> BoxFuture<'_, Result<Listing, PortError>> {
        let listing = self.state().listing().ok_or_else(|| PortError::Hub(Error::unavailable("the fake's devices fail")));
        Box::pin(async move { listing })
    }

    fn follow(&self, follower: Follower) {
        let listing = {
            let mut state = self.state();
            state.followers.push(follower.clone());
            state.listing()
        };
        follower(listing.as_ref());
    }

    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        let api = self.with(key, |state, at| {
            let plugged = &mut state.devices[at];
            if let Some(mismatch) = plugged.mismatch {
                return Err(PortError::Mismatch(mismatch));
            }
            plugged.found.presence = Presence::Open;
            plugged.found.route = Some(Route::Direct);
            plugged.found.holder = None;
            plugged.found.firmware = Some(format!("{} 0.1.0 (0a1b2c3)", plugged.found.product));
            Ok(plugged.api.clone())
        });
        let api = api.flatten();
        self.tell();
        Box::pin(async move { api })
    }

    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        let closed = self.with(key, |state, at| {
            let found = &mut state.devices[at].found;
            if found.presence == Presence::Open {
                found.presence = Presence::Present;
                found.route = None;
            }
        });
        self.tell();
        Box::pin(async move { closed })
    }

    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        let blinked = self.with(key, |state, at| {
            if let Some(mismatch) = state.devices[at].mismatch {
                return Err(PortError::Mismatch(mismatch));
            }
            state.identified.push(key.to_owned());
            Ok(())
        });
        let blinked = blinked.flatten();
        Box::pin(async move { blinked })
    }

    /// A move into the hub starts the hub when it does not run, as the real one does.
    fn move_to<'a>(&'a self, key: &'a str, to: Route) -> BoxFuture<'a, Result<(), PortError>> {
        let moved = self.with(key, |state, at| {
            let plugged = &mut state.devices[at];
            if plugged.found.presence != Presence::Open {
                return Err(PortError::NotOpen);
            }
            if let Some((refusal, reason)) = &plugged.refused {
                return Err(PortError::Move { refusal: *refusal, reason: reason.clone() });
            }
            if matches!(to, Route::Unknown(_)) {
                return Err(unknown_route());
            }
            plugged.found.route = Some(to);
            state.sources.hub |= to == Route::Hub;
            Ok(())
        });
        let moved = moved.and_then(|moved| moved);
        self.tell();
        Box::pin(async move { moved })
    }

    fn slot(&self, key: &str, path: &[u32]) -> BoxFuture<'static, Result<Arc<dyn MountBackend>, PortError>> {
        let slot = self.with(key, |state, at| {
            let slots = &state.devices[at].slots;
            let slot = slots.iter().find(|(place, _)| place == path).map(|(_, slot)| slot.clone());
            slot.ok_or_else(|| PortError::Hub(Error::unavailable("the fake's device has no such slot")))
        });
        let slot = slot.flatten();
        Box::pin(async move { slot })
    }

    fn discover(&self) -> BoxFuture<'_, Result<(), PortError>> {
        let mut state = self.state();
        let started = if state.sources.discover {
            state.sources.lan = true;
            state.sources.discover = false;
            Ok(true)
        } else if state.sources.lan {
            Ok(false)
        } else {
            Err(PortError::NoLan)
        };
        drop(state);
        if matches!(started, Ok(true)) {
            self.tell();
        }
        Box::pin(async move { started.map(drop) })
    }
}
