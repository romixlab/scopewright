//! Portwright's own mock in the test's process, mounted as a device, with what the mock does not serve fed by the
//! test.
//!
//! [MockPortwright] runs `portwright_mock` and a connection to it on a thread of its own, so a test needs no
//! tokio runtime. [MockPortwright::api] is a [MountBackend], as a hub's connection to a dongle is. The README lists
//! what the mock does not serve: [MockPortwright::feed] and [MockPortwright::answer] stand in for that.

use core::fmt;
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use portwright_mock::MockState;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_demo_dongle::{Backlog, Mount};
use sw_tree::Path as ItemPath;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::observe::Observed;
use wire_weaver::prelude::SerializeShrinkWrapOwned;
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;
use ww_si::units::Item;
use ww_si::{Count, Millis, Second};
use ww_snapshots::Resolver;
use ww_version::{FullVersionOwned, VersionOwned};

pub use portwright_mock as mock;
pub use portwright_mock::scene::Scene;
pub use sw_demo_dongle::FED_MAX;

/// How long a request or a change of the mock's state takes on the device's clock: the shortest time Portwright grants
/// between two changes of an observed property, so each change goes out at once.
pub const REQUEST_TIME: Millis<u32> = Millis::new(1);

/// The trait of `portwright_api` that a dongle serves.
const API_TRAIT: &str = "PortwrightApi";

/// The longest [MockPortwright::next] waits.
pub const WAIT_MAX: Millis<u32> = Millis::new(5_000);

/// Portwright's mock with a connection to it.
pub struct MockPortwright {
    mount: Mount,
    miss: Miss,
    /// The API the dongle declares in place of the newest.
    older: Option<Arc<ApiBundleOwned>>,
    /// The ids of the property it declares and does not serve.
    unserved: Option<Vec<u32>>,
}

/// Whether the next write gets no answer: set by a test, taken back by that write.
type Miss = Arc<AtomicBool>;

/// The one write [MockPortwright::miss_a_write] asked the dongle to leave without an answer.
#[derive(Debug)]
pub struct MissedWrite(Miss);

impl MissedWrite {
    /// Whether that write reached the dongle.
    #[must_use]
    pub fn has_come(&self) -> bool {
        !self.0.load(Ordering::SeqCst)
    }
}

/// The connection to the dongle, which can lose a write.
struct Line {
    dongle: Arc<dyn MountBackend>,
    miss: Miss,
    older: Option<Arc<ApiBundleOwned>>,
    unserved: Option<Vec<u32>>,
}

impl Line {
    /// Observes the level that has the property `index`, which the firmware does not serve: it grants the observation,
    /// and in place of each value of that property it counts a missed update.
    // spirit-level: allow(exact-units-plain-number) the index of a wire_weaver resource, a plain u32 in its paths and observed values
    async fn observe_without(&self, cx: &CallContext, level: &[u32], op: PathOp, index: u32) -> Result<PathAnswer, Error> {
        let mut observation = self.dongle.request(cx, level, op).await?.into_observation()?;
        let left_out = move |update| match update {
            Observed::Value { index: of, .. } if of == index => Observed::Missed { updates: 1 },
            update => update,
        };
        observation.updates = Box::pin(observation.updates.map(move |update| update.map(left_out)));
        Ok(PathAnswer::Observed(observation))
    }
}

impl ByPath for Line {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.older.clone().or_else(|| ByPath::api(&*self.dongle))
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        if matches!(op, PathOp::Write(_)) && self.miss.swap(false, Ordering::SeqCst) {
            return Box::pin(core::future::pending());
        }
        if let Some((&index, level)) = self.unserved.as_deref().and_then(<[u32]>::split_last) {
            match &op {
                PathOp::Observe(_) if path == level => return Box::pin(self.observe_without(cx, path, op, index)),
                PathOp::Read if path.split_last() == Some((&index, level)) => {
                    return Box::pin(core::future::ready(Err(Error::unimplemented("the firmware does not serve it"))));
                }
                _ => {}
            }
        }
        self.dongle.request(cx, path, op)
    }
}

impl MountBackend for Line {
    fn presence(&self) -> MountPresenceOwned {
        self.dongle.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.dongle.presence_changes()
    }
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
        let mount = block_on(Mount::start(state, REQUEST_TIME, Backlog::Kept));
        Self {
            mount: mount.expect("the mock starts and takes a connection"),
            miss: Miss::default(),
            older: None,
            unserved: None,
        }
    }

    /// Starts a dongle whose firmware declares the observed property at `path` (`"plug.cc"`) and does not serve it: a
    /// read answers `Unimplemented`, and an observation is granted and never has its value.
    ///
    /// # Panics
    ///
    /// When `path` names nothing, or the connection fails.
    #[must_use]
    pub fn start_unserved(path: &str) -> Self {
        let mock = Self::start();
        let api = ByPath::api(&*mock.mount.api()).expect("the mock declares its API");
        let property = ItemPath::parse(path, &api).expect("a path of the API").wire();
        Self { unserved: Some(property), ..mock }
    }

    /// Starts a dongle whose firmware serves `portwright_api` of `version`, as its saved snapshot declares it. Items
    /// that came later are not in its API, so nothing of the app finds them.
    ///
    /// # Panics
    ///
    /// When Portwright kept no snapshot of `version`, a definition in it is unknown, or the connection fails.
    #[must_use]
    pub fn start_older(version: VersionOwned) -> Self {
        let resolver = Resolver::offline(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."));
        let version = FullVersionOwned::new("portwright_api".to_owned(), version);
        let mut api = resolver.snapshot(&version).expect("a snapshot of that version").clone();
        let left_out = resolver.inline_skipped(&mut api).not_inlined;
        assert!(left_out.is_empty(), "definitions unknown to this app: {left_out:?}");
        // the root of a snapshot lists what the crate defines: the dongle serves one of its traits
        let mut defined = api.root.items.iter();
        let served = defined.find(|item| item.ident == API_TRAIT).expect("the crate defines the dongle's API");
        api.root = served.get_as_level(&api).expect("the snapshot has it").clone();
        Self { older: Some(Arc::new(api)), ..Self::start() }
    }

    /// The dongle's API, as a hub's connection gives it: `FakeHub::plug` and `Commands::mount` take it.
    #[must_use]
    pub fn api(&self) -> Arc<dyn MountBackend> {
        Arc::new(Line {
            dongle: self.mount.api(),
            miss: self.miss.clone(),
            older: self.older.clone(),
            unserved: self.unserved.clone(),
        })
    }

    /// Runs `change` on the mock's state and answers what it returns; every observed property is sent anew after it.
    /// It takes [REQUEST_TIME] on the device's clock; a property observed with a longer time between two changes waits
    /// for [Self::advance].
    ///
    /// # Panics
    ///
    /// When `change` panicked.
    pub fn with<T: Send + 'static>(&self, change: impl FnOnce(&mut MockState) -> T + Send + 'static) -> T {
        let mock = self.mount.mock().clone();
        self.run(async move {
            let answer = mock.with(change).await;
            mock.play(REQUEST_TIME.into()).await;
            answer
        })
    }

    /// What `read` finds in the mock's state. The device's clock stands still, so a test may look as often as it has to.
    ///
    /// # Panics
    ///
    /// When `read` panicked.
    pub fn look<T: Send + 'static>(&self, read: impl FnOnce(&MockState) -> T + Send + 'static) -> T {
        let mock = self.mount.mock().clone();
        self.run(async move { mock.with(|state| read(state)).await })
    }

    /// Moves the device's clock on by `by`, with the scene on its plug: samples, observed changes, log lines and PD
    /// records go out as they come due.
    ///
    /// # Panics
    ///
    /// When the mock's thread ended.
    pub fn advance(&self, by: Millis<u32>) {
        let mock = self.mount.mock().clone();
        self.run(async move { mock.play(by.into()).await });
    }

    /// From now on, whether the dongle leaves every request without an answer, as a stuck one does.
    pub fn stuck(&self, stuck: bool) {
        self.mount.mock().drop_requests(stuck);
    }

    /// The next write to the dongle gets no answer, and every request after it does. The answer tells
    /// whether that write came.
    #[must_use]
    pub fn miss_a_write(&self) -> MissedWrite {
        self.miss.store(true, Ordering::SeqCst);
        MissedWrite(self.miss.clone())
    }

    /// Sends `value`, taken at the device's time `at`, on the stream at `path`
    /// (`"gpio[0].pin[3].event"`): to whoever has it open and, from the first value on, to whoever opens it later.
    ///
    /// # Panics
    ///
    /// When `path` names nothing, or `value` does not encode. Past [FED_MAX] values the oldest go.
    pub fn feed<T: SerializeShrinkWrapOwned>(&self, path: &str, at: Option<Second>, value: &T) {
        self.mount.feed(path, at, value).expect("a value for a stream of Portwright's API");
    }

    /// Loses `lost` values of the stream at `path`: a gap comes in their place.
    ///
    /// # Panics
    ///
    /// As [Self::feed].
    pub fn lose(&self, path: &str, lost: Count<Item, u64>) {
        self.mount.lose(path, lost).expect("a stream of Portwright's API");
    }

    /// Answers `value` from now on to a read or a call at `path`. A method declared `-> Result<T, E>` takes a
    /// `Result<T, E>`. At a stream function it is what opening the stream answers.
    ///
    /// # Panics
    ///
    /// When `path` names nothing.
    pub fn answer<T: SerializeShrinkWrapOwned>(&self, path: &str, value: &T) {
        self.mount.answer(path, value).expect("a value for an item of Portwright's API");
    }

    /// The next of `items`, which this dongle sends or a test feeds.
    ///
    /// # Panics
    ///
    /// When nothing comes within [WAIT_MAX], the stream ended or it answered an error: a test never hangs on it.
    #[track_caller]
    pub fn next<T>(&self, items: &mut ItemStream<T>) -> T {
        let next = async { tokio::time::timeout(WAIT_MAX.into(), items.next()).await };
        let item = self.mount.runtime().block_on(next).expect("the mock sends in time; `advance` moves its clock");
        item.expect("the stream goes on").expect("an item, not an error")
    }

    /// Runs `work` on the mock's thread and waits for it.
    fn run<T: Send + 'static>(&self, work: impl Future<Output = T> + Send + 'static) -> T {
        block_on(self.mount.run(work)).expect("the mock's thread runs until this is dropped")
    }
}
