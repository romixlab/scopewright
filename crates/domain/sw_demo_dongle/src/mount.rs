//! Portwright's mock with a connection to it, mounted as a device.

use crate::fed::{Backlog, Fed};
use core::fmt;
use portwright_mock::{MockDevice, MockState};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_tree::{Path, PathError};
use tokio::runtime::{Builder, Handle};
use tokio::sync::oneshot;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, encode, item_at};
use wire_weaver::call::{BoxFuture, Error, ItemStream, Source};
use wire_weaver::prelude::SerializeShrinkWrapOwned;
use wire_weaver::slot::MountBackend;
use wire_weaver_client::{ClientConfig, DynClient};
use ww_api::mount::{ApiTag, MountPresenceOwned};
use ww_self::{ApiBundleOwned, Delivery};
use ww_si::units::Item;
use ww_si::{Count, Millis, Second};

/// Counts the mocks of this process: each needs a link path of its own.
static STARTED: AtomicUsize = AtomicUsize::new(0);

/// Portwright's mock on a thread of its own, with a connection to it. The thread ends when this is dropped.
///
/// What the mock does not serve is fed ([Mount::feed]) or answered ([Mount::answer]) in its place.
pub struct Mount {
    dongle: Arc<Dongle>,
    /// Ends the mock's thread when dropped.
    _stop: oneshot::Sender<()>,
}

/// Why the mock did not start, or could not be fed.
#[derive(Debug)]
pub enum MountError {
    /// Its thread or the runtime on it did not start.
    Thread(io::Error),
    /// It took no connection.
    Connect(Source),
    /// It serves no item of this path.
    Path(String, PathError),
    /// The build id of its log is longer than the log's type takes.
    BuildId,
    /// A value does not go into bytes.
    Encode(Error),
    /// Its thread ended.
    Ended,
}

impl fmt::Display for MountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Thread(e) => write!(f, "the mock's thread did not start: {e}"),
            Self::Connect(e) => write!(f, "the mock took no connection: {e}"),
            Self::Path(path, why) => write!(f, "the mock serves no {path}: {why}"),
            Self::BuildId => f.write_str("the build id of the mock's log is too long"),
            Self::Encode(e) => write!(f, "a value for the mock does not encode: {e}"),
            Self::Ended => f.write_str("the mock's thread ended"),
        }
    }
}

impl core::error::Error for MountError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Thread(e) => Some(e),
            Self::Connect(e) => Some(e.as_ref()),
            Self::Encode(e) => Some(e),
            Self::Path(_, e) => Some(e),
            Self::BuildId | Self::Ended => None,
        }
    }
}

/// The connection as a mount backend: what is fed or answered comes first, the mock serves the rest.
struct Dongle {
    mock: Arc<MockDevice>,
    client: DynClient,
    runtime: Handle,
    fed: Fed,
    /// How long a request takes on the device's clock.
    request_time: Millis<u32>,
}

impl fmt::Debug for Mount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mount").finish_non_exhaustive()
    }
}

impl Mount {
    /// Starts a dongle in `state`. Each request moves its clock on by `request_time`; a stream fed in its place
    /// starts with `backlog`.
    ///
    /// # Errors
    ///
    /// When its thread does not start or it takes no connection.
    pub async fn start(state: MockState, request_time: Millis<u32>, backlog: Backlog) -> Result<Self, MountError> {
        let path = format!("sw_demo_dongle/{}", STARTED.fetch_add(1, Ordering::Relaxed));
        let (ready, connected) = oneshot::channel();
        let (stop, stopped) = oneshot::channel::<()>();
        let run = move || {
            let runtime = match Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(e) => {
                    ready.send(Err(MountError::Thread(e))).ok();
                    return;
                }
            };
            runtime.block_on(async move {
                let mock = Arc::new(MockDevice::start_with(&path, state));
                // each request moves the dongle's clock on, so readings of it to steer it would too
                let config = ClientConfig::new().in_process_path(path).clock_sync(false);
                let client = DynClient::from_config(config).connect().await;
                let dongle = client.map(|client| Dongle {
                    mock,
                    client,
                    runtime: Handle::current(),
                    fed: Fed::new(backlog),
                    request_time,
                });
                // nobody waits once the starter gave up, and then `stop` is gone too
                ready.send(dongle.map_err(|e| MountError::Connect(Source::from(e)))).ok();
                stopped.await.ok();
            });
        };
        std::thread::Builder::new().name("mock-dongle".to_owned()).spawn(run).map_err(MountError::Thread)?;
        let dongle = connected.await.map_err(|_ended| MountError::Ended)??;
        Ok(Self { dongle: Arc::new(dongle), _stop: stop })
    }

    /// The dongle's API, as a hub's connection gives it.
    #[must_use]
    pub fn api(&self) -> Arc<dyn MountBackend> {
        self.dongle.clone()
    }

    /// The runtime of the mock's thread: what waits for a timer of the connection runs on it.
    #[must_use]
    pub fn runtime(&self) -> &Handle {
        &self.dongle.runtime
    }

    /// The running mock.
    #[must_use]
    pub fn mock(&self) -> &Arc<MockDevice> {
        &self.dongle.mock
    }

    /// Runs `work` on the mock's thread.
    ///
    /// # Errors
    ///
    /// When `work` panicked or the thread ended.
    pub async fn run<T: Send + 'static>(&self, work: impl Future<Output = T> + Send + 'static) -> Result<T, MountError> {
        self.dongle.runtime.spawn(work).await.map_err(|_ended| MountError::Ended)
    }

    /// Sends `value`, taken at the device's time `at`, on the stream at `path` (`"gpio[0].pin[3].event"`) to whoever
    /// has it open. The last [FED_MAX](crate::FED_MAX) are kept.
    ///
    /// # Errors
    ///
    /// When `path` names nothing or `value` does not encode.
    pub fn feed<T: SerializeShrinkWrapOwned>(&self, path: &str, at: Option<Second>, value: &T) -> Result<(), MountError> {
        self.dongle.fed.item(self.path(path)?, at, bytes(value)?);
        Ok(())
    }

    /// Loses `lost` values of the stream at `path`: a gap comes in their place.
    ///
    /// # Errors
    ///
    /// When `path` names nothing.
    pub fn lose(&self, path: &str, lost: Count<Item, u64>) -> Result<(), MountError> {
        self.dongle.fed.gap(self.path(path)?, lost);
        Ok(())
    }

    /// Serves the stream at `path` in the mock's place from now on, before anything is fed to it.
    ///
    /// # Errors
    ///
    /// When `path` names nothing.
    pub fn serve(&self, path: &str) -> Result<(), MountError> {
        self.dongle.fed.serve(self.path(path)?);
        Ok(())
    }

    /// Answers `value` from now on to a read or a call at `path`. A method declared `-> Result<T, E>` takes a
    /// `Result<T, E>`. At a stream function it is what opening the stream answers.
    ///
    /// # Errors
    ///
    /// When `path` names nothing or `value` does not encode.
    pub fn answer<T: SerializeShrinkWrapOwned>(&self, path: &str, value: &T) -> Result<(), MountError> {
        self.dongle.fed.answer(self.path(path)?, bytes(value)?);
        Ok(())
    }

    /// Answers `value` from now on to a call at `path` with exactly `args`; any other call there stays the mock's.
    ///
    /// # Errors
    ///
    /// When `path` names nothing, or `args` or `value` do not encode.
    pub fn answer_call<A, T>(&self, path: &str, args: &A, value: &T) -> Result<(), MountError>
    where
        A: SerializeShrinkWrapOwned,
        T: SerializeShrinkWrapOwned,
    {
        self.dongle.fed.answer_call(self.path(path)?, bytes(args)?, bytes(value)?);
        Ok(())
    }

    /// The ids of the item named `path`.
    ///
    /// # Errors
    ///
    /// When `path` names nothing.
    pub fn path(&self, path: &str) -> Result<Vec<u32>, MountError> {
        let model = ByPath::api(&*self.dongle).ok_or(MountError::Ended)?;
        let parsed = Path::parse(path, &model).map_err(|why| MountError::Path(path.to_owned(), why))?;
        Ok(parsed.wire())
    }
}

/// The bytes of `value` as the wire carries it.
fn bytes<T: SerializeShrinkWrapOwned>(value: &T) -> Result<Vec<u8>, MountError> {
    encode(value).map_err(MountError::Encode)
}

impl Dongle {
    /// Whether the item at `path` is a stream without positions.
    fn is_plain(&self, path: &[u32]) -> bool {
        let model = ByPath::api(self);
        let item = model.as_deref().and_then(|model| item_at(model, path));
        item.and_then(|item| item.kind.delivery()) == Some(Delivery::Plain)
    }
}

impl ByPath for Dongle {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        ByPath::api(self.client.cmd())
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        if let Some(answer) = self.fed.request(path, &op, self.is_plain(path)) {
            return Box::pin(core::future::ready(answer));
        }
        let (cmd, mock, request_time) = (self.client.cmd().clone(), self.mock.clone(), self.request_time);
        let (cx, path) = (*cx, path.to_vec());
        // The connection's timers need its runtime, whatever polls the answer.
        let work = self.runtime.spawn(async move {
            let answer = ByPath::request(&cmd, &cx, &path, op).await;
            // what the request changed reaches its observers
            mock.play(request_time.into()).await;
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

    fn api_tag(&self) -> Option<ApiTag> {
        self.client.cmd().api_tag()
    }
}
