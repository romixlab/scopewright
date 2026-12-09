//! A hub in memory: the devices a test plugs in, and what it asked of them.

use crate::port::{Found, HubPort, PortError, Presence};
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
            serial: serial.to_owned(),
            api: Some(format!("{product}_api@0.1.0")),
            presence: Presence::Present,
            location: Some("usb 3-1".to_owned()),
        };
        let mut state = self.state();
        state.devices.retain(|plugged| plugged.found.key != key);
        state.devices.push(Plugged { found, api });
        key
    }

    /// Unplugs the device of `key`: the hub lists it as gone.
    pub fn unplug(&self, key: &str) {
        for plugged in &mut self.state().devices {
            if plugged.found.key == key {
                plugged.found.presence = Presence::Gone;
            }
        }
    }

    /// Stops or starts the hub.
    pub fn set_running(&self, running: bool) {
        self.state().running = running;
    }

    /// The keys of the devices blinked, in order.
    #[must_use]
    pub fn identified(&self) -> Vec<String> {
        self.state().identified.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("a panic while the fake hub was held poisoned it")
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
        let found = if state.running {
            Ok(state.devices.iter().map(|plugged| plugged.found.clone()).collect())
        } else {
            Err(PortError::NoHub)
        };
        Box::pin(async move { found })
    }

    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        let api = self.with(key, |state, at| {
            state.devices[at].found.presence = Presence::Open;
            state.devices[at].api.clone()
        });
        Box::pin(async move { api })
    }

    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        let closed = self.with(key, |state, at| state.devices[at].found.presence = Presence::Present);
        Box::pin(async move { closed })
    }

    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        let blinked = self.with(key, |state, _| state.identified.push(key.to_owned()));
        Box::pin(async move { blinked })
    }
}
