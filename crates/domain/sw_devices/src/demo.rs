//! The pretend device of the demo beside another port's devices (PLAT-10).
//!
//! A [DemoPort] lists the device only while someone holds a [DemoPlug] of it. It starts none by itself, and its other
//! devices are the wrapped port's.

use crate::beside::{self, Beside, Heard};
use crate::port::{Follower, Found, HubPort, Listing, MoveRefusal, PortError, Presence, Route};
use crate::sound::SoundInput;
#[cfg(not(target_arch = "wasm32"))]
use crate::{port::ArmRefused, ww_hub::ArmedLevel, ww_hub::OwnValues};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::slot::MountBackend;
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// What the key of a pretend device starts with. A count follows: a new one is never taken for one that went.
const DEMO_KEY_PREFIX: &str = "demo:";

/// Makes pretend devices.
pub trait DemoMaker: Send + Sync {
    /// Starts a device: its time stands still until [DemoDevice::advance] moves it.
    fn start(&self) -> BoxFuture<'_, Result<Arc<dyn DemoDevice>, Error>>;
}

/// A running pretend device. Whatever it runs on ends when the last holder drops it.
pub trait DemoDevice: Send + Sync {
    /// The device as the list shows it. The port gives it its key, presence and route.
    fn found(&self) -> Found;

    /// Its API, to mount under its role.
    fn api(&self) -> Arc<dyn MountBackend>;

    /// Moves its time on by `by`: what happens in that time happens now.
    fn advance(&self, by: Millis<u32>) -> BoxFuture<'_, Result<(), Error>>;
}

/// The demo's device, plugged in until the last clone of this is dropped.
#[derive(Clone)]
pub struct DemoPlug(Arc<Plugged>);

impl core::fmt::Debug for DemoPlug {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("DemoPlug").field(&self.0.key).finish()
    }
}

impl DemoPlug {
    /// The key the port lists the device by.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.0.key
    }

    /// The device, for the clock that moves it: holding this does not keep it plugged in.
    #[must_use]
    pub fn device(&self) -> Weak<dyn DemoDevice> {
        Arc::downgrade(&self.0.device)
    }
}

/// A plugged device; dropping it takes the device from the list.
struct Plugged {
    key: String,
    device: Arc<dyn DemoDevice>,
    port: Weak<Shared>,
}

impl Drop for Plugged {
    fn drop(&mut self) {
        let Some(port) = self.port.upgrade() else { return };
        let mut held = port.held();
        // a newer one may be plugged in by now
        if held.plugged.strong_count() == 0 {
            held.open = false;
        }
        drop(held);
        beside::tell(port.as_ref());
    }
}

/// The devices of another port, and the demo's pretend one while it is plugged in.
pub struct DemoPort {
    shared: Arc<Shared>,
}

/// What the port, its plug and the follower it gave the other port share.
struct Shared {
    inner: Arc<dyn HubPort>,
    maker: Arc<dyn DemoMaker>,
    heard: Heard,
    held: Mutex<Held>,
}

/// The port's state.
#[derive(Default)]
struct Held {
    plugged: Weak<Plugged>,
    /// Devices plugged in so far.
    count: Count<Item, u64>,
    /// Whether the plugged device is open.
    open: bool,
}

impl DemoPort {
    /// The devices of `inner`, and the one `maker` starts when it is plugged in.
    #[must_use]
    pub fn new(inner: Arc<dyn HubPort>, maker: Arc<dyn DemoMaker>) -> Self {
        Self {
            shared: Arc::new(Shared { inner, maker, heard: Heard::default(), held: Mutex::default() }),
        }
    }
}

impl Shared {
    fn held(&self) -> MutexGuard<'_, Held> {
        crate::lock::locked(&self.held)
    }

    /// The plugged device, if `key` is its.
    fn plugged(&self, key: &str) -> Option<Arc<Plugged>> {
        let plugged = self.held().plugged.upgrade();
        plugged.filter(|plugged| plugged.key == key)
    }

    /// Whether the plugged device is open from now on.
    fn set_open(&self, open: bool) {
        let was = core::mem::replace(&mut self.held().open, open);
        if was != open {
            beside::tell(self);
        }
    }
}

impl Beside for Shared {
    fn inner(&self) -> &Arc<dyn HubPort> {
        &self.inner
    }

    fn heard(&self) -> &Heard {
        &self.heard
    }

    fn merged(&self, mut listing: Listing) -> Listing {
        let (plugged, open) = {
            let held = self.held();
            (held.plugged.upgrade(), held.open)
        };
        if let Some(plugged) = plugged {
            listing.found.push(Found {
                key: plugged.key.clone(),
                presence: if open { Presence::Open } else { Presence::Present },
                route: open.then_some(Route::Direct),
                ..plugged.device.found()
            });
            listing.found.sort_by(|a, b| a.key.cmp(&b.key));
        }
        listing
    }
}

impl HubPort for DemoPort {
    fn devices(&self) -> BoxFuture<'_, Result<Listing, PortError>> {
        Box::pin(async move { Ok(self.shared.merged(self.shared.inner.devices().await?)) })
    }

    fn follow(&self, follower: Follower) {
        beside::follow(&self.shared, follower);
    }

    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        if !key.starts_with(DEMO_KEY_PREFIX) {
            return self.shared.inner.open(key);
        }
        Box::pin(async move {
            let plugged = self.shared.plugged(key).ok_or(PortError::UnknownDevice)?;
            self.shared.set_open(true);
            Ok(plugged.device.api())
        })
    }

    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        if !key.starts_with(DEMO_KEY_PREFIX) {
            return self.shared.inner.close(key);
        }
        Box::pin(async move {
            if self.shared.plugged(key).is_some() {
                self.shared.set_open(false);
            }
            Ok(())
        })
    }

    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        if !key.starts_with(DEMO_KEY_PREFIX) {
            return self.shared.inner.identify(key);
        }
        let error = Error::unimplemented("the demo's device is in this app, with no light to blink");
        Box::pin(async { Err(PortError::Hub(error)) })
    }

    fn move_to<'a>(&'a self, key: &'a str, to: Route) -> BoxFuture<'a, Result<(), PortError>> {
        if !key.starts_with(DEMO_KEY_PREFIX) {
            return self.shared.inner.move_to(key, to);
        }
        let reason = "the demo's device is in this app, never in the hub".to_owned();
        Box::pin(async { Err(PortError::Move { refusal: MoveRefusal::Stayed, reason }) })
    }

    // the pretend device guards nothing: the port behind knows no such key and says so
    #[cfg(not(target_arch = "wasm32"))]
    fn arm(&self, key: &str, level: &[u32]) -> BoxFuture<'static, Result<ArmedLevel, ArmRefused>> {
        self.shared.inner.arm(key, level)
    }

    #[cfg(not(target_arch = "wasm32"))]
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

    fn demo_apart(&self) -> BoxFuture<'_, Result<Option<Arc<dyn DemoDevice>>, Error>> {
        Box::pin(async move { self.shared.maker.start().await.map(Some) })
    }

    fn plug_demo(&self) -> BoxFuture<'_, Result<Option<DemoPlug>, Error>> {
        Box::pin(async move {
            let running = self.shared.held().plugged.upgrade();
            if let Some(plugged) = running {
                return Ok(Some(DemoPlug(plugged)));
            }
            let device = self.shared.maker.start().await?;
            let mut held = self.shared.held();
            // another caller may have started one meanwhile; this one ends unseen
            if let Some(plugged) = held.plugged.upgrade() {
                return Ok(Some(DemoPlug(plugged)));
            }
            held.count += Count::new(1);
            let key = format!("{DEMO_KEY_PREFIX}{}", held.count.get());
            let plugged = Arc::new(Plugged { key, device, port: Arc::downgrade(&self.shared) });
            held.plugged = Arc::downgrade(&plugged);
            held.open = false;
            drop(held);
            beside::tell(self.shared.as_ref());
            Ok(Some(DemoPlug(plugged)))
        })
    }
}
