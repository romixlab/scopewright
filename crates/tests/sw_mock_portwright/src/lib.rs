//! Portwright's own mock in the test's process, mounted as a device, with what the mock does not serve fed by the
//! test.
//!
//! [MockPortwright] runs the mock of `portwright-core` and a connection to it on a thread of its own, so a test needs no
//! tokio runtime. [MockPortwright::api] is a [MountBackend], as a hub's connection to a dongle is. The README lists
//! what the mock does not serve: [MockPortwright::feed] and [MockPortwright::answer] stand in for that.

mod fed;

use core::fmt;
use fed::Fed;
use futures_lite::StreamExt as _;
use portwright_core::mock::{MockDevice, MockState};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use sw_tree::Path;
use tokio::runtime::{Builder, Handle};
use tokio::sync::oneshot;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, encode, item_at};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::prelude::SerializeShrinkWrapOwned;
use wire_weaver::slot::MountBackend;
use wire_weaver_client::{ClientConfig, DynClient};
use ww_api::mount::MountPresenceOwned;
use ww_self::{ApiBundleOwned, Delivery};
use ww_si::units::Item;
use ww_si::{Count, Millis, Second};

pub use fed::FED_MAX;
pub use portwright_core::mock;
pub use portwright_core::mock::scene::Scene;

/// How long a request or a change of the mock's state takes on the device's clock: the shortest time Portwright grants
/// between two changes of an observed property, so each change goes out at once.
pub const REQUEST_TIME: Millis<u32> = Millis::new(1);

/// The longest [MockPortwright::next] waits.
pub const WAIT_MAX: Millis<u32> = Millis::new(5_000);

/// Counts the mocks of this process: each needs a link path of its own.
static STARTED: AtomicUsize = AtomicUsize::new(0);

/// Portwright's mock with a connection to it.
pub struct MockPortwright {
    dongle: Arc<Dongle>,
    /// Ends the mock's thread when dropped.
    _stop: oneshot::Sender<()>,
}

/// The connection as a mount backend: what a test feeds or answers comes first, the mock serves the rest.
struct Dongle {
    mock: Arc<MockDevice>,
    client: DynClient,
    runtime: Handle,
    fed: Fed,
}

impl fmt::Debug for MockPortwright {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MockPortwright").finish_non_exhaustive()
    }
}

impl Default for MockPortwright {
    fn default() -> Self {
        Self::start()
    }
}

impl MockPortwright {
    /// Starts a dongle as it is after a boot, with nothing on its plug.
    ///
    /// # Panics
    ///
    /// When the connection to the mock fails.
    #[must_use]
    pub fn start() -> Self {
        Self::start_with(MockState::default())
    }

    /// Starts a dongle with `scene` on its plug.
    ///
    /// The clock moves by [REQUEST_TIME] with each request, and by [Self::advance].
    ///
    /// # Panics
    ///
    /// When the connection to the mock fails.
    #[must_use]
    pub fn start_scene(scene: Scene) -> Self {
        Self::start_with(scene.state())
    }

    /// Starts a dongle in `state`.
    ///
    /// # Panics
    ///
    /// When the connection to the mock fails.
    #[must_use]
    pub fn start_with(state: MockState) -> Self {
        let path = format!("sw_mock_portwright/{}", STARTED.fetch_add(1, Ordering::Relaxed));
        let (ready, connected) = mpsc::channel();
        let (stop, stopped) = oneshot::channel();
        std::thread::spawn(move || {
            let runtime = Builder::new_current_thread().enable_all().build().expect("a runtime for the mock");
            runtime.block_on(async move {
                let mock = Arc::new(MockDevice::start_with(&path, state));
                let config = ClientConfig::new().in_process_path(path);
                let client = DynClient::from_config(config).connect().await;
                let dongle = client.map(|client| Dongle { mock, client, runtime: Handle::current(), fed: Fed::default() });
                // Both ends are gone only when the test is.
                ready.send(dongle).ok();
                stopped.await.ok();
            });
        });
        let dongle = connected.recv().expect("the mock's thread answers").expect("the mock takes a connection");
        Self { dongle: Arc::new(dongle), _stop: stop }
    }

    /// The dongle's API, as a hub's connection gives it: `FakeHub::plug` and `Commands::mount` take it.
    #[must_use]
    pub fn api(&self) -> Arc<dyn MountBackend> {
        self.dongle.clone()
    }

    /// Runs `change` on the mock's state and answers what it returns; every observed property is sent anew after it.
    /// It takes [REQUEST_TIME] on the device's clock; a property observed with a longer time between two changes waits
    /// for [Self::advance].
    ///
    /// # Panics
    ///
    /// When `change` panicked.
    pub fn with<T: Send + 'static>(&self, change: impl FnOnce(&mut MockState) -> T + Send + 'static) -> T {
        let mock = self.dongle.mock.clone();
        self.run(async move {
            let answer = mock.with(change).await;
            mock.play(REQUEST_TIME.into()).await;
            answer
        })
    }

    /// Moves the device's clock on by `by`, with the scene on its plug: samples, observed changes, log lines and PD
    /// records go out as they come due.
    ///
    /// # Panics
    ///
    /// When the mock's thread ended.
    pub fn advance(&self, by: Millis<u32>) {
        let mock = self.dongle.mock.clone();
        self.run(async move { mock.play(by.into()).await });
    }

    /// From now on, whether the dongle leaves every request without an answer, as a stuck one does.
    pub fn stuck(&self, stuck: bool) {
        self.dongle.mock.drop_requests(stuck);
    }

    /// Sends `value`, taken at the device's time `at`, on the stream at `path`
    /// (`"gpio[0].pin[3].event"`): to whoever has it open and, from the first value on, to whoever opens it later.
    ///
    /// # Panics
    ///
    /// When `path` names nothing, or after [FED_MAX] values.
    pub fn feed<T: SerializeShrinkWrapOwned>(&self, path: &str, at: Option<Second>, value: &T) {
        self.dongle.fed.item(self.path(path), at, bytes(value));
    }

    /// Loses `lost` values of the stream at `path`: a gap comes in their place.
    ///
    /// # Panics
    ///
    /// As [Self::feed].
    pub fn lose(&self, path: &str, lost: Count<Item, u64>) {
        self.dongle.fed.gap(self.path(path), lost);
    }

    /// Answers `value` from now on to a read or a call at `path`. A method declared `-> Result<T, E>` takes a
    /// `Result<T, E>`. At a stream function it is what opening the stream answers.
    ///
    /// # Panics
    ///
    /// When `path` names nothing.
    pub fn answer<T: SerializeShrinkWrapOwned>(&self, path: &str, value: &T) {
        self.dongle.fed.answer(self.path(path), bytes(value));
    }

    /// The next of `items`, which this dongle sends or a test feeds.
    ///
    /// # Panics
    ///
    /// When nothing comes within [WAIT_MAX], the stream ended or it answered an error: a test never hangs on it.
    #[track_caller]
    pub fn next<T>(&self, items: &mut ItemStream<T>) -> T {
        let next = async { tokio::time::timeout(WAIT_MAX.into(), items.next()).await };
        let item = self.dongle.runtime.block_on(next).expect("the mock sends in time; `advance` moves its clock");
        item.expect("the stream goes on").expect("an item, not an error")
    }

    /// The ids of the item named `path`.
    fn path(&self, path: &str) -> Vec<u32> {
        let model = self.dongle.api().expect("the mock tells its API");
        Path::parse(path, &model).expect("a path of Portwright's API").wire()
    }

    /// Runs `work` on the mock's thread and waits for it.
    fn run<T: Send + 'static>(&self, work: impl Future<Output = T> + Send + 'static) -> T {
        let (done, answer) = mpsc::channel();
        self.dongle.runtime.spawn(async move { done.send(work.await).ok() });
        answer.recv().expect("the mock's thread runs until this is dropped")
    }
}

impl Dongle {
    /// Whether the item at `path` is a stream without positions.
    fn is_plain(&self, path: &[u32]) -> bool {
        let model = ByPath::api(self);
        let item = model.as_deref().and_then(|model| item_at(model, path));
        item.and_then(|item| item.kind.delivery()) == Some(Delivery::Plain)
    }
}

/// The bytes of `value` as the wire carries it.
fn bytes<T: SerializeShrinkWrapOwned>(value: &T) -> Vec<u8> {
    encode(value).expect("a value of the test encodes")
}

impl ByPath for Dongle {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        ByPath::api(self.client.cmd())
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        if let Some(answer) = self.fed.request(path, &op, self.is_plain(path)) {
            return Box::pin(core::future::ready(answer));
        }
        let (cmd, mock) = (self.client.cmd().clone(), self.mock.clone());
        let (cx, path) = (*cx, path.to_vec());
        // The connection's timers need its runtime, whatever polls the answer.
        let work = self.runtime.spawn(async move {
            let answer = ByPath::request(&cmd, &cx, &path, op).await;
            // what the request changed reaches its observers
            mock.play(REQUEST_TIME.into()).await;
            answer
        });
        Box::pin(async move { work.await.map_err(Error::internal)? })
    }
}

impl MountBackend for Dongle {
    fn presence(&self) -> MountPresenceOwned {
        self.client.cmd().presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.client.cmd().presence_changes()
    }
}
