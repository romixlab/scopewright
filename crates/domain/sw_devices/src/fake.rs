//! A hub in memory: the devices a test plugs in, and what it asked of them.

use crate::port::{Follower, Found, HubPort, PortError, Presence, Route};
use std::sync::{Arc, Mutex, MutexGuard};
use wire_weaver::call::BoxFuture;
use wire_weaver::slot::MountBackend;

/// A device plugged into the [FakeHub].
struct Plugged {
    found: Found,
    api: Arc<dyn MountBackend>,
}

/// What the [FakeHub] holds.
#[derive(Default)]
struct State {
    running: bool,
    devices: Vec<Plugged>,
    identified: Vec<String>,
    followers: Vec<Follower>,
}

impl State {
    fn found(&self) -> Vec<Found> {
        self.devices.iter().map(|plugged| plugged.found.clone()).collect()
    }
}

/// A WireWeaver hub in memory: it finds the devices a test plugs in and serves each one's API when opened.
pub struct FakeHub {
    state: Mutex<State>,
}

impl Default for FakeHub {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeHub {
    /// A running hub that finds nothing.
    #[must_use]
    pub fn new() -> Self {
        Self { state: Mutex::new(State { running: true, ..State::default() }) }
    }

    /// Plugs in a device of `product` and `serial` that serves `api`, in place of one of the same key; its key is
    /// `usb:1209:0001:<serial>`.
    pub fn plug(&self, product: &str, serial: &str, api: Arc<dyn MountBackend>) -> String {
        let key = format!("usb:1209:0001:{serial}");
        let found = Found {
            key: key.clone(),
            product: product.to_owned(),
            short_name: None,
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
        state.devices.push(Plugged { found, api });
        drop(state);
        self.tell();
        key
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

    /// Stops or starts the hub; its followers hear that it went away or the devices it finds again.
    pub fn set_running(&self, running: bool) {
        self.state().running = running;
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

    /// Gives the devices to every follower, or that the hub is stopped, the hub's state free for what a follower asks
    /// back.
    fn tell(&self) {
        let (found, followers) = {
            let state = self.state();
            (state.running.then(|| state.found()), state.followers.clone())
        };
        for follower in followers {
            follower(found.as_deref());
        }
    }

    /// Runs `act` on the device of `key`, while the hub runs.
    fn with<T>(&self, key: &str, act: impl FnOnce(&mut State, usize) -> T) -> Result<T, PortError> {
        let mut state = self.state();
        if !state.running {
            return Err(PortError::NoHub);
        }
        let at = state
            .devices
            .iter()
            .position(|plugged| plugged.found.key == key && plugged.found.presence != Presence::Gone);
        let at = at.ok_or(PortError::UnknownDevice)?;
        Ok(act(&mut state, at))
    }
}

impl HubPort for FakeHub {
    fn devices(&self) -> BoxFuture<'_, Result<Vec<Found>, PortError>> {
        let state = self.state();
        let found = if state.running { Ok(state.found()) } else { Err(PortError::NoHub) };
        Box::pin(async move { found })
    }

    fn follow(&self, follower: Follower) {
        let found = {
            let mut state = self.state();
            state.followers.push(follower.clone());
            state.running.then(|| state.found())
        };
        follower(found.as_deref());
    }

    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        let api = self.with(key, |state, at| {
            let plugged = &mut state.devices[at];
            plugged.found.presence = Presence::Open;
            plugged.found.route = Some(Route::Direct);
            plugged.found.holder = None;
            plugged.found.firmware = Some(format!("{} 0.1.0 (0a1b2c3)", plugged.found.product));
            plugged.api.clone()
        });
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
        let blinked = self.with(key, |state, _| state.identified.push(key.to_owned()));
        Box::pin(async move { blinked })
    }
}
