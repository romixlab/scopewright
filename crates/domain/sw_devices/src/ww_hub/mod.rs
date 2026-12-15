//! The devices as a [HubPort], through wire_weaver's device list: those the WireWeaver hub has while it runs, and those
//! of this PC found directly (USB, the LAN, devices served in this process), followed as they change.
//!
//! The port has a runtime of its own, so its futures run under any executor, a window's included. No hub is started
//! to list or open a device: only a move into the hub starts one.

mod device;
mod list;
mod marks;

use crate::port::{Follower, HubPort, Listing, PortError, Route, Sources};
use core::time::Duration;
use device::OpenedDevices;
use futures_lite::future::or;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::Notify;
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
    /// The hub of this user, while it runs, and every device of this PC.
    User,
    /// A hub of its own at this socket, as a test runs one, and the devices served in this process.
    Socket(PathBuf),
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
    list: DeviceList,
    /// The LAN is searched.
    lan: bool,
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
        let (list, lan) = device_list(&at);
        let inner = Arc::new(Inner {
            at,
            list,
            lan,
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

/// The list of the devices at `at`, and whether it searches the LAN. Debug probes are left to the hub (DEV-16).
fn device_list(at: &HubAt) -> (DeviceList, bool) {
    match at {
        HubAt::User => match Discovery::start() {
            Ok(discovery) => (DeviceList::new().no_rtt().lan(discovery), true),
            Err(e) => {
                marks::no_lan(&e);
                (DeviceList::new().no_rtt(), false)
            }
        },
        HubAt::Socket(socket) => (DeviceList::new().hub_at(socket.clone()).no_usb().no_rtt().no_lock_files(), false),
    }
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
            let listed = inner.list.list().await.map_err(|e| PortError::Hub(Error::unavailable(e)))?;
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
            let closed = device::close(opened).await;
            inner.changed.notify_one();
            closed
        })
    }

    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        let (inner, key) = (self.inner.clone(), key.to_owned());
        self.on_runtime(async move {
            let client = locked(&inner.opened).client(&key);
            match client {
                Some(client) => device::identify(&client).await,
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
}

impl Inner {
    /// Where this port's devices are listed from, given its hub state.
    fn sources(&self) -> Sources {
        let (hub, usb) = match &self.at {
            HubAt::User => (hub_running(), true),
            HubAt::Socket(socket) => (socket.exists(), false),
        };
        Sources { hub, usb, lan: self.lan, in_process: true, rtt: false }
    }

    /// `listed` as the session sees it, with what this app knows of the devices it opened; kept for opening them.
    fn listing(&self, listed: &[ListedDevice]) -> Listing {
        listed.clone_into(&mut locked(&self.listed));
        let mut opened = locked(&self.opened);
        opened.drop_lost();
        let found = listed.iter().map(|device| list::found(device, &opened)).collect();
        Listing { found, sources: self.sources() }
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
                let firmware = device::firmware(&client).await;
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
        match inner.list.watch().await {
            Ok(watch) => follow_watch(&inner, watch).await,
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
    /// Time to look whether the hub started or stopped.
    Look,
}

/// Tells the followers of each change of `watch`, of this app, and of the hub starting or stopping, until the watch
/// ends.
async fn follow_watch(inner: &Inner, mut watch: DeviceWatch) {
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
        let heard = or(from_list, or(from_app, from_clock)).await;
        if matches!(heard, Heard::List(false)) {
            return;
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

/// The state behind `mutex`; a panic while another holder had it poisoned it, and this one panics too.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while the port's state was held poisoned it")
}
