//! The devices as a [HubPort], through wire_weaver's device list: those the WireWeaver hub has while it runs, and those
//! of this PC found directly (USB, the LAN, devices served in this process), followed as they change.
//!
//! The port has a runtime of its own, so its futures run under any executor, a window's included. No hub is started
//! to list or open a device: only a move into the hub starts one.

mod arm;
mod device;
mod list;
mod marks;

use crate::client;
use crate::lock::locked;
use crate::port::{ArmRefused, Follower, HubPort, Listing, PortError, Route, Serial, Sound, Sources};
pub use arm::{ArmEnd, ArmLost, ArmedLevel, LevelArming, OwnValue, OwnValues};
use core::time::Duration;
use device::OpenedDevices;
use futures_lite::future::or;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::Notify;
use tokio::task::AbortHandle;
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::slot::MountBackend;
use wire_weaver_client::device_list::{DeviceList, DeviceWatch, ListedDevice};
use wire_weaver_client::discovery::Discovery;
use wire_weaver_client::hub::hub_running;
use wire_weaver_client::ww_si::Secs;

/// How often the port looks whether the hub started or stopped, and how long it waits before it lists anew after a
/// list failed.
const LOOK_AGAIN: Secs<u32> = Secs::new(1);

/// Where the hub listens, and so which devices are listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubAt {
    /// The hub of this user, while it runs, every device of this PC, and the servers on the LAN from `LanStart` on.
    User(LanStart),
    /// A hub of its own, as a test runs one, and the devices served in this process; no LAN.
    Socket {
        /// Where the hub listens.
        path: PathBuf,
        /// How long a call to a device waits for its answer.
        answer_max: Secs<u32>,
    },
}

/// When the search of the LAN starts. It is the port's only socket on the network: on Windows the firewall asks the
/// person about it, so it waits for the act that needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanStart {
    /// With the port; a search that fails to start waits for [HubPort::discover].
    AtStart,
    /// At the first [HubPort::discover].
    OnDiscover,
}

/// The devices of this PC and of the WireWeaver hub.
pub struct WwHub {
    inner: Arc<Inner>,
    /// Ends with the port, after the devices it holds are closed. `Some` until the port is dropped.
    runtime: Option<Runtime>,
}

/// What the port's calls and its follower share.
struct Inner {
    at: HubAt,
    /// The device list, replaced by one with the LAN when its search starts.
    searched: Mutex<Searched>,
    /// Ends the watch of a device list that was replaced.
    relist: Notify,
    opened: Mutex<OpenedDevices>,
    /// The devices as last listed: how each is opened.
    listed: Mutex<Vec<ListedDevice>>,
    followers: Mutex<Vec<Follower>>,
    /// Asks the task that follows the devices to tell the followers: it alone does, so the last listing they hear is
    /// the latest.
    changed: Notify,
}

impl WwHub {
    /// The devices at `at`; the hub need not run, the port finds it when it starts.
    ///
    /// # Errors
    ///
    /// When the threads the port runs on could not start.
    pub fn new(at: HubAt) -> io::Result<Self> {
        let runtime = Builder::new_multi_thread().worker_threads(1).thread_name("ww-hub").enable_all().build()?;
        let searched = Mutex::new(Searched::of(&at));
        let inner = Arc::new(Inner {
            at,
            searched,
            relist: Notify::new(),
            opened: Mutex::default(),
            listed: Mutex::default(),
            followers: Mutex::default(),
            changed: Notify::new(),
        });
        runtime.spawn(follow_devices(inner.clone()));
        Ok(Self { inner, runtime: Some(runtime) })
    }

    /// Runs `work` on the port's own runtime, whatever polls the answer.
    fn on_runtime<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T, PortError>> + Send + 'static,
    ) -> BoxFuture<'static, Result<T, PortError>> {
        let runtime = self.runtime.as_ref().expect("the runtime ends in drop alone").handle().clone();
        Box::pin(async move {
            match runtime.spawn(work).await {
                Ok(answer) => answer,
                Err(e) => Err(PortError::Hub(Error::internal(e))),
            }
        })
    }
}

/// Ends a task that nobody waits for any more.
struct EndsWithWaiter(AbortHandle);

impl Drop for EndsWithWaiter {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Whether the port searches the LAN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lan {
    /// Its servers are listed.
    On,
    /// The search starts at [HubPort::discover].
    Waits,
    /// This port lists no LAN.
    Never,
}

/// The device list and how it searches the LAN.
#[derive(Clone)]
struct Searched {
    list: Arc<DeviceList>,
    lan: Lan,
}

impl Searched {
    /// The list of the devices at `at`, with the LAN when its search starts with the port.
    fn of(at: &HubAt) -> Self {
        match at {
            HubAt::User(LanStart::AtStart) => match Discovery::start() {
                Ok(discovery) => Self::with_lan(discovery),
                Err(e) => {
                    marks::no_lan(&e);
                    Self { list: Arc::new(user_list()), lan: Lan::Waits }
                }
            },
            HubAt::User(LanStart::OnDiscover) => Self { list: Arc::new(user_list()), lan: Lan::Waits },
            HubAt::Socket { path, .. } => {
                let list = DeviceList::new().hub_at(path.clone()).no_usb().no_rtt().no_lock_files();
                Self { list: Arc::new(list), lan: Lan::Never }
            }
        }
    }

    /// The list of the user's devices with the servers `discovery` finds on the LAN.
    fn with_lan(discovery: Discovery) -> Self {
        Self { list: Arc::new(user_list().lan(discovery)), lan: Lan::On }
    }
}

/// The list of the user's devices, the LAN aside. Debug probes are left to the hub (DEV-16).
fn user_list() -> DeviceList {
    DeviceList::new().no_rtt()
}

impl Drop for WwHub {
    fn drop(&mut self) {
        // Each device hears a goodbye while the runtime still drives its connection.
        locked(&self.inner.opened).clear();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

impl HubPort for WwHub {
    fn devices(&self) -> BoxFuture<'_, Result<Listing, PortError>> {
        let inner = self.inner.clone();
        self.on_runtime(async move {
            let listed = inner.list().list().await.map_err(|e| PortError::Hub(Error::unavailable(e)))?;
            Ok(inner.listing(&listed))
        })
    }

    fn follow(&self, follower: Follower) {
        locked(&self.inner.followers).push(follower);
        self.inner.changed.notify_one();
    }

    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        let (inner, key) = (self.inner.clone(), key.to_owned());
        self.on_runtime(async move {
            let api = inner.open(&key).await;
            // The list told of the device before this app knew that it has it.
            inner.changed.notify_one();
            api
        })
    }

    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        let (inner, key) = (self.inner.clone(), key.to_owned());
        self.on_runtime(async move {
            let opened = locked(&inner.opened).take(&key);
            let Some(opened) = opened else { return Ok(()) };
            let closed = client::close(opened).await;
            inner.changed.notify_one();
            closed
        })
    }

    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        let (inner, key) = (self.inner.clone(), key.to_owned());
        self.on_runtime(async move {
            let client = locked(&inner.opened).client(&key);
            match client {
                Some(client) => client::identify(&client).await,
                None => device::identify_closed(&inner.at, &key, inner.listed(&key).as_ref()).await,
            }
        })
    }

    fn move_to<'a>(&'a self, key: &'a str, to: Route) -> BoxFuture<'a, Result<(), PortError>> {
        let (inner, key) = (self.inner.clone(), key.to_owned());
        self.on_runtime(async move {
            let client = locked(&inner.opened).client(&key).ok_or(PortError::NotOpen)?;
            let moved = device::move_to(&client, to).await;
            inner.changed.notify_one();
            moved
        })
    }

    fn arm(&self, key: &str, level: &[u32]) -> BoxFuture<'static, Result<ArmedLevel, ArmRefused>> {
        let client = locked(&self.inner.opened).client(key);
        let level = level.to_vec();
        let runtime = self.runtime.as_ref().expect("the runtime ends in drop alone").handle().clone();
        Box::pin(async move {
            let client = client.ok_or_else(|| ArmRefused::Refused("the device is not open".to_owned()))?;
            let taking = runtime.spawn(async move { arm::take(client.cmd().clone(), level).await });
            // a script that gives up leaves no request behind, which would keep the level from the next one
            let _ends = EndsWithWaiter(taking.abort_handle());
            taking.await.unwrap_or_else(|e| Err(ArmRefused::Refused(e.to_string())))
        })
    }

    fn own_values(&self, key: &str, property: &[u32]) -> Result<OwnValues, String> {
        let client = locked(&self.inner.opened).client(key).ok_or("the device is not open")?;
        arm::own_values(client.cmd(), property)
    }

    fn slot(&self, key: &str, path: &[u32]) -> BoxFuture<'static, Result<Arc<dyn MountBackend>, PortError>> {
        let client = locked(&self.inner.opened).client(key);
        let path = path.to_vec();
        self.on_runtime(async move { client::slot(&*client.ok_or(PortError::NotOpen)?, &path).await })
    }

    fn discover(&self) -> BoxFuture<'_, Result<(), PortError>> {
        let inner = self.inner.clone();
        self.on_runtime(async move { inner.discover() })
    }
}

impl Inner {
    /// Where this port's devices are listed from, given its hub state.
    fn sources(&self) -> Sources {
        let (hub, usb) = match &self.at {
            HubAt::User(_) => (hub_running(), true),
            HubAt::Socket { path, .. } => (path.exists(), false),
        };
        let lan = locked(&self.searched).lan;
        Sources {
            hub,
            usb,
            lan: lan == Lan::On,
            in_process: true,
            rtt: false,
            discover: lan == Lan::Waits,
            sound: Sound::Unsearched,
            serial: Serial::Unsearched,
        }
    }

    /// The device list as it is now.
    fn list(&self) -> Arc<DeviceList> {
        locked(&self.searched).list.clone()
    }

    /// Starts the search of the LAN where it waits, and has the devices followed on the list with it.
    fn discover(&self) -> Result<(), PortError> {
        match locked(&self.searched).lan {
            Lan::On => return Ok(()),
            Lan::Never => return Err(PortError::NoLan),
            Lan::Waits => {}
        }
        let discovery = Discovery::start().map_err(|e| {
            marks::no_lan(&e);
            PortError::LanStart(Box::new(e))
        })?;
        {
            let mut searched = locked(&self.searched);
            // A call at the same time started it first; this one's search ends here.
            if searched.lan != Lan::Waits {
                return Ok(());
            }
            *searched = Searched::with_lan(discovery);
        }
        marks::lan_started();
        self.relist.notify_one();
        Ok(())
    }

    /// `listed` as the session sees it, with what this app knows of the devices it opened; kept for opening them.
    fn listing(&self, listed: &[ListedDevice]) -> Listing {
        listed.clone_into(&mut locked(&self.listed));
        let sources = self.sources();
        let mut opened = locked(&self.opened);
        opened.drop_lost();
        let found = listed.iter().map(|device| list::found(device, &opened)).collect();
        Listing { found, sources }
    }

    /// The device of `key` as last listed.
    fn listed(&self, key: &str) -> Option<ListedDevice> {
        locked(&self.listed).iter().find(|device| device.key == key).cloned()
    }

    /// Gives `listing` to every follower, `None` for devices that cannot be read.
    fn tell(&self, listing: Option<&Listing>) {
        let followers = locked(&self.followers).clone();
        for follower in followers {
            follower(listing);
        }
    }

    async fn open(&self, key: &str) -> Result<Arc<dyn MountBackend>, PortError> {
        let known = locked(&self.opened).begin(key)?;
        if let Some(client) = known {
            return Ok(Arc::new(client.cmd().clone()));
        }
        let opened = match device::connect(&self.at, key, self.listed(key).as_ref()).await {
            Ok(client) => {
                let firmware = client::firmware(&client).await;
                Ok((Arc::new(client), firmware))
            }
            Err(e) => Err(e),
        };
        let client = locked(&self.opened).finish(key, opened)?;
        Ok(Arc::new(client.cmd().clone()))
    }
}

/// Follows the devices and tells the followers of each change, for the life of the port.
async fn follow_devices(inner: Arc<Inner>) {
    loop {
        let list = inner.list();
        match list.watch().await {
            Ok(watch) => {
                if follow_watch(&inner, watch).await == Ended::Replaced {
                    continue;
                }
            }
            Err(e) => {
                marks::list_failed(&e);
                inner.tell(None);
            }
        }
        tokio::time::sleep(Duration::from(LOOK_AGAIN)).await;
    }
}

/// What the task that follows the devices waits for.
enum Heard {
    /// The list changed, or the watch ended.
    List(bool),
    /// This app opened, closed or moved a device, or follows the port anew.
    App,
    /// The device list was replaced.
    Replaced,
    /// Time to look whether the hub started or stopped.
    Look,
}

/// Why the watch of a device list ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// The list stopped it.
    Stopped,
    /// The list was replaced: the new one is watched at once.
    Replaced,
}

/// Tells the followers of each change of `watch`, of this app, and of the hub starting or stopping, until the watch
/// ends or its list is replaced.
async fn follow_watch(inner: &Inner, mut watch: DeviceWatch) -> Ended {
    let mut told = inner.listing(watch.devices());
    inner.tell(Some(&told));
    let mut look = tokio::time::interval(Duration::from(LOOK_AGAIN));
    loop {
        let from_list = async { Heard::List(watch.next().await.is_some()) };
        let from_app = async {
            inner.changed.notified().await;
            Heard::App
        };
        let from_clock = async {
            look.tick().await;
            Heard::Look
        };
        let from_relist = async {
            inner.relist.notified().await;
            Heard::Replaced
        };
        let heard = or(from_list, or(from_app, or(from_relist, from_clock))).await;
        match heard {
            Heard::List(false) => return Ended::Stopped,
            Heard::Replaced => return Ended::Replaced,
            Heard::List(true) | Heard::App | Heard::Look => {}
        }
        let now = inner.listing(watch.devices());
        if matches!(heard, Heard::Look) && now == told {
            continue;
        }
        match (told.sources.hub, now.sources.hub) {
            (false, true) => marks::hub_found(),
            (true, false) => marks::hub_lost(),
            _ => {}
        }
        inner.tell(Some(&now));
        told = now;
    }
}

/// The route of a connection, as the port names it.
fn route(route: wire_weaver_client::Route) -> Route {
    match route {
        wire_weaver_client::Route::Direct => Route::Direct,
        wire_weaver_client::Route::Hub => Route::Hub,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_task_nobody_waits_for_ends_and_lets_go_of_what_it_has() {
        let (held, let_go) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _held = held;
            core::future::pending::<()>().await;
        });
        drop(EndsWithWaiter(task.abort_handle()));
        assert!(let_go.await.is_err(), "what the task had is dropped");
        assert!(task.await.is_err_and(|e| e.is_cancelled()));
    }
}
