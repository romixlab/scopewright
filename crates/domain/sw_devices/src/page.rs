//! The one device a browser page reaches: that whose page it is, or one its address names, over a WebSocket (PLAT-6).
//!
//! A page searches no network, so the device is listed from the start. What it is shows once it was connected: until
//! then it is a [UNKNOWN_PRODUCT]. The browser hides why a connection was refused, so a refusal names the likely
//! cause: a device takes one network client at a time. A device that answered is told by what it said.

use crate::client::{self, cut};
use crate::lock::locked;
use crate::port::{Follower, Found, HubPort, Listing, PortError, Presence, Route, Sources, unknown_route};
use std::sync::{Arc, Mutex, Weak};
use sw_api::sw_api_types::{PRODUCT_MAX, ROLE_MAX};
use sw_api::sw_devices_api::{API_NAME_MAX, FIRMWARE_MAX, LOCATION_MAX};
use tokio::sync::oneshot;
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::slot::MountBackend;
use wire_weaver_client::snapshots::Resolver;
use wire_weaver_client::ww_si::Secs;
use wire_weaver_client::{ClientConfig, ClientKind, ClientMeta, ConnectionState, DynClient};

/// The product of the page's device until it told its API.
pub const UNKNOWN_PRODUCT: &str = "device";

/// What follows a failed connection's cause: why it likely failed, and what to do.
const ONE_CLIENT: &str = "The device takes one network client at a time: close the other tab or program that \
    has it, then connect again. On an https page the browser also has to allow this site to reach the local network";

/// How long the device may take to answer. The start of the app keeps the page's one thread busy for seconds, and an
/// answer waits for it; the browser may also ask the person first. A refusal comes at once.
const ANSWER_MAX: Secs<u32> = Secs::new(30);

/// Runs a piece of work to its end, on a runtime or on the page's event loop.
pub type Spawn = Arc<dyn Fn(BoxFuture<'static, ()>) + Send + Sync>;

/// A port to one device by its WebSocket address, which is not connected before [HubPort::open].
pub struct PageDevice {
    inner: Arc<Inner>,
}

struct Inner {
    /// `ws:<host>`.
    key: String,
    url: String,
    /// Finds the traits of shared crates that the device leaves out of its API's description.
    snapshots: &'static Resolver,
    spawn: Spawn,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    client: Option<Arc<DynClient>>,
    /// A connection is being made, so the device is never asked for two.
    opening: bool,
    api: Option<Api>,
    firmware: Option<String>,
    board: Option<String>,
    followers: Vec<Follower>,
}

/// What the device told of its API.
struct Api {
    /// `crate@version`.
    name: String,
    /// Named after the crate.
    product: String,
    short_name: Option<String>,
}

impl Api {
    fn of(client: &DynClient) -> Self {
        let api = client.device_api_info().user_api_version;
        Self {
            name: format!("{}@{}", api.crate_id, client::version(&api.version)),
            product: client::product_of(&api.crate_id).to_owned(),
            short_name: client.device_introspect().and_then(|api| api.api_bundle.short_name.clone()),
        }
    }
}

impl PageDevice {
    /// The device at `url`, `ws://<host>/ww`; its connections run on `spawn`. `snapshots` finds the
    /// traits of shared crates that the device names without describing them: a page has no folder of them and fetches none.
    #[must_use]
    pub fn new(url: &str, snapshots: &'static Resolver, spawn: Spawn) -> Self {
        let inner = Inner {
            key: format!("ws:{}", host_of(url)),
            url: url.to_owned(),
            snapshots,
            spawn,
            state: Mutex::default(),
        };
        Self { inner: Arc::new(inner) }
    }

    /// The key it lists the device under.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.inner.key
    }

    /// Runs `work` for the device of `key` on the port's runtime; its answer.
    fn run<T, W>(&self, key: &str, work: impl FnOnce(Arc<Inner>) -> W) -> BoxFuture<'static, Result<T, PortError>>
    where
        T: Send + 'static,
        W: Future<Output = Result<T, PortError>> + Send + 'static,
    {
        if key != self.inner.key {
            return Box::pin(core::future::ready(Err(PortError::UnknownDevice)));
        }
        let (answer, answered) = oneshot::channel();
        let work = work(Arc::clone(&self.inner));
        (self.inner.spawn)(Box::pin(async move {
            // The caller may have gone: the work is done all the same.
            answer.send(work.await).ok();
        }));
        Box::pin(async move { answered.await.unwrap_or_else(|gone| Err(PortError::Hub(Error::internal(gone)))) })
    }
}

/// `host[:port]` of `url`.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

impl Inner {
    fn config(&self) -> ClientConfig {
        let meta = ClientMeta::new().kind(ClientKind::Gui).app_version(env!("CARGO_PKG_VERSION"));
        ClientConfig::new()
            .client_meta(meta)
            .resolver(self.snapshots)
            // no hub stands between, so this connection keeps the device's clock on UTC and its `time_map` has points
            .clock_sync(true)
            .websocket_urls(vec![self.url.clone()])
            .link_setup_timeout(ANSWER_MAX.into())
    }

    async fn connect(&self, config: ClientConfig) -> Result<DynClient, PortError> {
        client::connect_with(config).await.map_err(|refused| match refused.error {
            PortError::Hub(cause) => {
                let hint = if refused.maybe_taken { ONE_CLIENT } else { "" };
                let told = format!("{} did not connect: {cause}. {hint}", self.url);
                PortError::Hub(Error::unavailable(told.trim_end().to_owned()))
            }
            error => error,
        })
    }

    /// The device as listed now.
    fn listing(&self) -> Listing {
        let state = locked(&self.state);
        let up = state.client.as_ref().map(|client| is_up(client));
        let product = state.api.as_ref().map_or(UNKNOWN_PRODUCT, |api| &api.product);
        let found = Found {
            key: self.key.clone(),
            product: cut(product, PRODUCT_MAX),
            short_name: state.api.as_ref().and_then(|api| api.short_name.as_deref()).map(|name| cut(name, ROLE_MAX)),
            board: state.board.clone(),
            serial: String::new(),
            api: state.api.as_ref().map(|api| cut(&api.name, API_NAME_MAX)),
            presence: if up.is_some() { Presence::Open } else { Presence::Present },
            location: Some(cut(&self.url, LOCATION_MAX)),
            firmware: state.firmware.as_deref().map(|line| cut(line, FIRMWARE_MAX)),
            route: up.filter(|up| *up).map(|_| Route::Direct),
            holder: None,
        };
        Listing { found: vec![found], sources: Sources::default() }
    }

    /// Gives every follower the listing, the state free for what one asks back.
    fn tell(&self) {
        let followers = locked(&self.state).followers.clone();
        let listing = self.listing();
        for follower in followers {
            follower(Some(&listing));
        }
    }

    /// The connection that is open, else a new one.
    async fn open(self: Arc<Self>) -> Result<Arc<dyn MountBackend>, PortError> {
        {
            let mut state = locked(&self.state);
            if let Some(client) = &state.client {
                return Ok(Arc::new(client.cmd().clone()));
            }
            if state.opening {
                return Err(PortError::Hub(Error::unavailable("the device is being opened already")));
            }
            state.opening = true;
        }
        let connected = self.connect(self.config()).await;
        let (firmware, board) = match &connected {
            Ok(client) => (client::firmware(client).await, client::board(client).await),
            Err(_) => (None, None),
        };
        let client = {
            let mut state = locked(&self.state);
            state.opening = false;
            let client = Arc::new(connected?);
            state.api = Some(Api::of(&client));
            state.firmware = firmware;
            state.board = board;
            state.client = Some(Arc::clone(&client));
            client
        };
        (self.spawn)(Box::pin(watch(Arc::downgrade(&self), Arc::downgrade(&client))));
        self.tell();
        Ok(Arc::new(client.cmd().clone()))
    }

    async fn close(self: Arc<Self>) -> Result<(), PortError> {
        let Some(client) = locked(&self.state).client.take() else {
            return Ok(());
        };
        let closed = client::close(client).await;
        self.tell();
        closed
    }

    /// Blinks the device, over a connection of its own while it is not open.
    async fn identify(self: Arc<Self>) -> Result<(), PortError> {
        let open = locked(&self.state).client.clone();
        if let Some(client) = open {
            return client::identify(&client).await;
        }
        let client = self.connect(self.config().traits_only().clock_sync(false)).await?;
        let blinked = client::identify(&client).await;
        blinked.and(client::close(Arc::new(client)).await)
    }
}

/// Whether the connection of `client` is up.
fn is_up(client: &DynClient) -> bool {
    let state = client.cmd().connection_state();
    state.is_none_or(|state| matches!(*state.borrow(), ConnectionState::Connected { .. }))
}

/// Tells the followers of `port` each change of the connection of `client`, until it ended for good: the device is
/// then no longer open.
async fn watch(port: Weak<Inner>, client: Weak<DynClient>) {
    let Some(mut state) = client.upgrade().and_then(|client| client.cmd().connection_state()) else {
        return;
    };
    loop {
        let changed = state.changed().await.is_ok();
        let ended = !changed || matches!(*state.borrow_and_update(), ConnectionState::Disconnected);
        let Some(port) = port.upgrade() else { return };
        if ended {
            // one opened since stays
            locked(&port.state).client.take_if(|open| core::ptr::eq(Arc::as_ptr(open), client.as_ptr()));
        }
        port.tell();
        if ended {
            return;
        }
    }
}

impl HubPort for PageDevice {
    fn devices(&self) -> BoxFuture<'_, Result<Listing, PortError>> {
        Box::pin(async { Ok(self.inner.listing()) })
    }

    fn follow(&self, follower: Follower) {
        locked(&self.inner.state).followers.push(Arc::clone(&follower));
        follower(Some(&self.inner.listing()));
    }

    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        self.run(key, Inner::open)
    }

    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        self.run(key, Inner::close)
    }

    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        self.run(key, Inner::identify)
    }

    fn move_to<'a>(&'a self, key: &'a str, to: Route) -> BoxFuture<'a, Result<(), PortError>> {
        let refused = match to {
            _ if key != self.inner.key => Err(PortError::UnknownDevice),
            Route::Direct => Ok(()),
            Route::Hub => Err(PortError::Move {
                refusal: crate::port::MoveRefusal::NoHub,
                reason: "a browser page reaches no WireWeaver hub".to_owned(),
            }),
            Route::Unknown(_) => Err(unknown_route()),
        };
        Box::pin(core::future::ready(refused))
    }

    fn slot(&self, key: &str, path: &[u32]) -> BoxFuture<'static, Result<Arc<dyn MountBackend>, PortError>> {
        let path = path.to_vec();
        self.run(key, |inner| async move {
            let client = locked(&inner.state).client.clone();
            client::slot(&*client.ok_or(PortError::NotOpen)?, &path).await
        })
    }

    fn discover(&self) -> BoxFuture<'_, Result<(), PortError>> {
        Box::pin(core::future::ready(Err(PortError::NoLan)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_of_an_address_names_the_device() {
        for (url, host) in [
            ("ws://10.156.97.1/ww", "10.156.97.1"),
            ("ws://dongle.local:8080/ww?x=1", "dongle.local:8080"),
            ("ws://10.0.0.1", "10.0.0.1"),
        ] {
            assert_eq!(host_of(url), host, "{url}");
        }
    }
}
