//! The running WireWeaver hub as a [HubPort]: its devices, followed as they change, and the devices this app opens.
//!
//! The port has a runtime of its own, so its futures run under any executor, a window's included.

mod device;
mod list;
mod marks;

use crate::port::{Follower, Found, HubPort, PortError};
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
use wire_weaver_client::hub::{HubClient, HubUnavailable, ensure_running};
use wire_weaver_client::ww_si::Secs;
use wire_weaver_client::{ClientConfig, PreparedConnection, StreamError};
use ww_hub_api::{DeviceEntryOwned, EventOwned};

/// How long the port waits before it looks for a hub again that did not run or went away.
const HUB_RETRY: Secs<u32> = Secs::new(1);
/// How often a list is asked for: once on the connection there is, once on a fresh one when that was lost.
const LIST_TRIES_MAX: usize = 2;

/// Where the hub listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubAt {
    /// The hub of this user.
    User,
    /// A hub of its own at this socket, as a test runs one: each device goes through it.
    Socket(PathBuf),
}

/// The running WireWeaver hub.
// TODO(DEV-8): list the devices of this PC while no hub runs
pub struct WwHub {
    inner: Arc<Inner>,
    /// Ends with the port, after the devices it holds are closed. `Some` until the port is dropped.
    runtime: Option<Runtime>,
}

/// What the port's calls and its follower share.
struct Inner {
    at: HubAt,
    /// The connection to the hub, while there is one.
    hub: Mutex<Option<Arc<HubClient>>>,
    opened: Mutex<OpenedDevices>,
    followers: Mutex<Vec<Follower>>,
    /// Asks the task that follows the hub to tell the followers: it alone does, so the last list they hear is the
    /// latest.
    changed: Notify,
}

impl WwHub {
    /// The hub at `at`, which need not run yet: the port finds it when it starts.
    ///
    /// # Errors
    ///
    /// When the threads the port runs on could not start.
    pub fn new(at: HubAt) -> io::Result<Self> {
        let runtime = Builder::new_multi_thread().worker_threads(1).thread_name("ww-hub").enable_all().build()?;
        let inner = Arc::new(Inner {
            at,
            hub: Mutex::default(),
            opened: Mutex::default(),
            followers: Mutex::default(),
            changed: Notify::new(),
        });
        runtime.spawn(follow_hub(inner.clone()));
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
    fn devices(&self) -> BoxFuture<'_, Result<Vec<Found>, PortError>> {
        let inner = self.inner.clone();
        self.on_runtime(async move { inner.devices().await })
    }

    fn follow(&self, follower: Follower) {
        locked(&self.inner.followers).push(follower);
        self.inner.changed.notify_one();
    }

    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        let (inner, key) = (self.inner.clone(), key.to_owned());
        self.on_runtime(async move {
            let api = inner.open(&key).await;
            // The hub told of the device before this app knew that it has it.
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
                None => device::identify_closed(&inner.at, &key).await,
            }
        })
    }
}

impl Inner {
    /// The connection to the hub, made when there is none. Of two made at once the first stays.
    async fn hub(&self) -> Result<Arc<HubClient>, PortError> {
        let known = locked(&self.hub).clone();
        if let Some(hub) = known {
            return Ok(hub);
        }
        let made = Arc::new(connect_hub(&self.at).await?);
        let mut hub = locked(&self.hub);
        if hub.is_none() {
            marks::hub_found();
        }
        Ok(hub.get_or_insert(made).clone())
    }

    /// Lets go of the connection `lost`, so the next call makes a new one.
    fn forget(&self, lost: &Arc<HubClient>) {
        let mut hub = locked(&self.hub);
        if hub.as_ref().is_some_and(|hub| Arc::ptr_eq(hub, lost)) {
            *hub = None;
            marks::hub_lost();
        }
    }

    async fn devices(&self) -> Result<Vec<Found>, PortError> {
        let mut failed = PortError::NoHub;
        for _ in 0..LIST_TRIES_MAX {
            let hub = self.hub().await?;
            match hub.registry().devices().call().await {
                Ok(entries) => return Ok(self.found(entries)),
                Err(e) => {
                    failed = PortError::Hub(Error::unavailable(e));
                    self.forget(&hub);
                }
            }
        }
        Err(failed)
    }

    /// The hub's `entries`, with what this app knows of the devices it opened.
    fn found(&self, entries: Vec<DeviceEntryOwned>) -> Vec<Found> {
        let mut opened = locked(&self.opened);
        opened.drop_lost();
        entries.into_iter().map(|entry| list::found(entry, &opened)).collect()
    }

    /// Gives the devices now to every follower, or that the hub went away.
    async fn tell(&self) {
        match self.devices().await {
            Ok(found) => self.tell_followers(Some(&found)),
            Err(PortError::NoHub) => self.tell_followers(None),
            Err(e) => marks::list_failed(&e),
        }
    }

    /// Gives `found` to every follower, `None` for a hub not reached.
    fn tell_followers(&self, found: Option<&[Found]>) {
        let followers = locked(&self.followers).clone();
        for follower in followers {
            follower(found);
        }
    }

    async fn open(&self, key: &str) -> Result<Arc<dyn MountBackend>, PortError> {
        let known = locked(&self.opened).begin(key)?;
        if let Some(client) = known {
            return Ok(Arc::new(client.cmd().clone()));
        }
        let opened = match device::connect(&self.at, key).await {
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

/// Connects to the hub at `at`; none is started when none runs.
async fn connect_hub(at: &HubAt) -> Result<HubClient, PortError> {
    let config = match at {
        HubAt::User => {
            ensure_running(false).await.map_err(|e| match e {
                HubUnavailable::NotRunning => PortError::NoHub,
                e => PortError::Hub(Error::unavailable(e)),
            })?;
            ClientConfig::new().hub_api()
        }
        HubAt::Socket(socket) => {
            if !socket.exists() {
                return Err(PortError::NoHub);
            }
            ClientConfig::new().hub_api_at(socket.display().to_string())
        }
    };
    // A connection that ended is made anew by the port, so a call on a lost one fails at once.
    let client = PreparedConnection::<HubClient>::new(config.hub_reconnect(None)).connect().await;
    client.map_err(|e| PortError::Hub(Error::unavailable(e)))
}

/// Keeps a connection to the hub and tells the followers of each change, for the life of the port.
async fn follow_hub(inner: Arc<Inner>) {
    loop {
        match inner.hub().await {
            Ok(hub) => {
                follow_events(&inner, &hub).await;
                inner.forget(&hub);
                inner.tell_followers(None);
            }
            Err(PortError::NoHub) => {}
            Err(e) => marks::list_failed(&e),
        }
        tokio::time::sleep(Duration::from(HUB_RETRY)).await;
    }
}

/// What the task that follows the hub waits for.
enum Heard {
    /// The hub told of a change, or its connection ended.
    Hub(Result<EventOwned, StreamError>),
    /// This app opened or closed a device, or follows the port anew.
    App,
}

/// Tells the followers of each change of the hub and of this app, until the connection ends or the hub hands over.
async fn follow_events(inner: &Inner, hub: &HubClient) {
    let mut events = match hub.registry().events().call().await {
        Ok(events) => events,
        Err(e) => return marks::list_failed(&PortError::Hub(Error::unavailable(e))),
    };
    // After the subscription, so no change falls between the two.
    inner.tell().await;
    loop {
        let from_hub = async { Heard::Hub(events.recv().await) };
        let from_app = async {
            inner.changed.notified().await;
            Heard::App
        };
        let event = match or(from_hub, from_app).await {
            Heard::Hub(Ok(event)) => event,
            Heard::Hub(Err(_ended)) => return,
            Heard::App => {
                inner.tell().await;
                continue;
            }
        };
        match event {
            EventOwned::Handover => return,
            // Programs coming and going and claims on resources change no device.
            EventOwned::ClientJoined { .. } | EventOwned::ClientLeft { .. } | EventOwned::Claimed { .. } | EventOwned::Released { .. } => {}
            EventOwned::Unplugged { key } => {
                locked(&inner.opened).forget_firmware(&key);
                inner.tell().await;
            }
            _ => inner.tell().await,
        }
    }
}

/// The state behind `mutex`; a panic while another holder had it poisoned it, and this one panics too.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while the port's state was held poisoned it")
}
