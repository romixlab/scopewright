//! A device whose levels a program arms through `ww_arming::Arming`, on a clock the test moves: the generated server and
//! the table of `ww_device` answer, as in a firmware.

use crate::ANSWER_MAX;
use core::time::Duration;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread;
use sw_hub_testkit_api::{ARMED_TEST_DEVICE_FULL_GID, ARMED_TEST_DEVICE_WIRE_VERSION};
use tokio::runtime::{Builder, Handle};
use tokio::sync::{oneshot, watch};
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, decode, encode};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::lifecycle::{ArmTable, Gate, Instant, Levels, ResetCause, Start};
use wire_weaver::prelude::*;
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use wire_weaver::ww_version::{ApiHashPair, FullVersion, ImageFacts};
use wire_weaver::{CallContext, CriticalSectionRawMutex, EventQueue, WireWeaverAsyncApiBackend};
use wire_weaver_client::in_process::{self, DeviceRx, DeviceTx};
use wire_weaver_client::ww_client_server::{self, ResourceIndex};
use wire_weaver_client::{ClientConfig, DynClient};
use ww_arming::{ArmId, End, NotArmed, TakeOwned};
use ww_device::arming::Arms;
use ww_device::{Clock, LinkConfig, LinkEvent, Server};
use ww_error::CommonError;
use ww_self::{ApiBundleOwned, ApiItemOwned, ApiLevelOwned};
use ww_si::{Micros, Millis};

// Named by the generated servers.
use {exact_units as _, ww_stream as _};

/// Axes the device has.
const AXES: u32 = 2;
/// The levels a program can arm: the motor, two axes and the fan.
const PLACES: usize = telling::PLACES;
/// The longest message the device takes and writes.
const MESSAGE_LEN_MAX: usize = 1_024;
/// The id the test's program drew. It is the program's secret, so nothing may ever show it.
const PROGRAM: ArmId = ArmId::from_random(0x5EC2_E700_1234_5678);
/// How far the clock of the observed properties goes on with each turn: past any time a host asks for between two values.
const TURN: Micros<u64> = Micros::new(1_000_000);
/// The times of the link, longer than a test moves the clock: only the armed levels have deadlines.
const PING_INTERVAL: Duration = Duration::from_secs(1_000);
const PEER_TIMEOUT: Duration = Duration::from_secs(3_000);

/// Counts the devices of this process: each needs a link path of its own.
static STARTED: AtomicUsize = AtomicUsize::new(0);

/// What an [ArmedDevice] tells of its levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmedKind {
    /// It serves the property `state`: who has a level, and how the last arming ended.
    Telling,
    /// It leaves `state` out, as a small firmware does.
    Silent,
}

/// A level of an [ArmedDevice].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmedLevel {
    /// `motor`: needs a program, 500 ms.
    Motor,
    /// `axis[0]`: needs a program, 1 s. Beside it lies `axis[1]`.
    FirstAxis,
    /// `fan`: runs without a program too, 2 s.
    Fan,
}

impl ArmedLevel {
    /// Its item in the root, and its index there.
    fn at(self) -> (&'static str, Option<u32>) {
        match self {
            Self::Motor => ("motor", None),
            Self::FirstAxis => ("axis", Some(0)),
            Self::Fan => ("fan", None),
        }
    }
}

/// A running device with a connection to it. Its thread ends when this is dropped.
pub struct ArmedDevice {
    served: Arc<Served>,
    clock: watch::Sender<Instant>,
    /// The device writes no value any more: each is refused.
    refuses: Arc<AtomicBool>,
    /// Ends the device's thread when dropped.
    _stop: oneshot::Sender<()>,
}

impl ArmedDevice {
    /// Starts the device out of reset, with its start values written, and connects to it.
    ///
    /// # Panics
    ///
    /// When its thread does not start or it takes no connection.
    #[must_use]
    pub fn start(kind: ArmedKind) -> Self {
        let path = format!("sw_hub_testkit/armed/{}", STARTED.fetch_add(1, Ordering::Relaxed));
        let (clock, time) = watch::channel(Instant::from_millis(1_000));
        let refuses = Arc::new(AtomicBool::new(false));
        let (ready, connected) = sync_channel(1);
        let (stop, stopped) = oneshot::channel::<()>();
        let (refusing, time) = (refuses.clone(), HandClock(time));
        let run = move || {
            let runtime = Builder::new_current_thread().enable_all().build().expect("a runtime for the device");
            // registered before the host looks for it
            let medium = in_process::device(&path, MESSAGE_LEN_MAX);
            runtime.block_on(async {
                let host = async {
                    let served = Served { client: connect(&path).await, runtime: Handle::current() };
                    ready.send(served).expect("the starter waits");
                    // dropped, never sent
                    stopped.await.ok();
                };
                match kind {
                    ArmedKind::Telling => beside(serve::<TellingBench>(medium, time, refusing), host).await,
                    ArmedKind::Silent => beside(serve::<SilentBench>(medium, time, refusing), host).await,
                }
            });
        };
        thread::Builder::new().name("armed-device".to_owned()).spawn(run).expect("a thread for the device");
        let served = connected.recv().expect("the device takes a connection");
        Self { served: Arc::new(served), clock, refuses, _stop: stop }
    }

    /// The device's API, as a hub's connection gives it.
    #[must_use]
    pub fn api(&self) -> Arc<dyn MountBackend> {
        self.served.clone()
    }

    /// The program `who` arms `level` for the time of the API's author; the time in force. It gives no sign of life
    /// after that.
    ///
    /// # Errors
    ///
    /// The device's refusal.
    pub async fn arm(&self, level: ArmedLevel, who: &str) -> Result<Millis<UNib32>, Error> {
        let take = TakeOwned { time: None, who: who.to_owned() };
        decode(&self.call(level, "arm", encode(&(PROGRAM, take))?).await?)
    }

    /// The program ends its arming of `level`, `how` it says.
    ///
    /// # Errors
    ///
    /// The device's refusal of the call; in it, that the program does not have the level.
    pub async fn disarm(&self, level: ArmedLevel, how: End) -> Result<Result<(), NotArmed>, Error> {
        decode(&self.call(level, "disarm", encode(&(PROGRAM, how))?).await?)
    }

    /// Moves the device's clock on by `time`: a level whose time is over goes to its safe values.
    pub fn pass(&self, time: Millis<u64>) {
        self.clock.send_modify(|now| *now = *now + Duration::from_millis(time.get()));
    }

    /// From now on the device cannot write any value, so no safe value either.
    pub fn refuse_values(&self) {
        self.refuses.store(true, Ordering::SeqCst);
    }

    /// Calls the method `name` of the trait mounted in `level`.
    async fn call(&self, level: ArmedLevel, name: &str, args: Vec<u8>) -> Result<Vec<u8>, Error> {
        let model = ByPath::api(&*self.served).expect("the device describes itself");
        let (named, index) = level.at();
        let item = item_of(&model.root, named);
        let arming = item_of(item.get_as_level(&model).expect("a level"), "arming");
        let method = item_of(arming.get_as_level(&model).expect("the trait"), name);
        let ids = [Some(item.id.0), index, Some(arming.id.0), Some(method.id.0)];
        let path: Vec<u32> = ids.into_iter().flatten().collect();
        let cx = CallContext::default();
        self.served.request(&cx, &path, PathOp::Call(args)).await?.into_bytes()
    }
}

/// The item `name` of `level`.
fn item_of<'a>(level: &'a ApiLevelOwned, name: &str) -> &'a ApiItemOwned {
    level.items.iter().find(|item| item.ident == name).expect("an item of the device")
}

/// Connects to the device at `path`; no real time ends the connection.
async fn connect(path: &str) -> DynClient {
    let config = ClientConfig::new()
        .in_process_path(path.to_owned())
        .clock_sync(false)
        .peer_timeout(None)
        .default_timeout(ANSWER_MAX.into());
    DynClient::from_config(config).connect().await.expect("the device takes a connection")
}

/// Runs the device beside its host, until the host is done.
async fn beside(device: impl Future<Output = ()>, host: impl Future<Output = ()>) {
    tokio::select! {
        () = device => {}
        () = host => {}
    }
}

/// The connection as a mount backend.
struct Served {
    client: DynClient,
    runtime: Handle,
}

impl ByPath for Served {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        ByPath::api(self.client.cmd())
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let (cmd, cx, path) = (self.client.cmd().clone(), *cx, path.to_vec());
        // the connection's timers need its runtime, whatever polls the answer
        let work = self.runtime.spawn(async move { ByPath::request(&cmd, &cx, &path, op).await });
        Box::pin(async move { work.await.map_err(Error::internal)? })
    }
}

impl MountBackend for Served {
    fn presence(&self) -> MountPresenceOwned {
        self.client.cmd().presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.client.cmd().presence_changes()
    }
}

/// The device's clock, which the test moves.
struct HandClock(watch::Receiver<Instant>);

impl Clock for HandClock {
    fn now(&self) -> Instant {
        *self.0.borrow()
    }

    async fn wait_until(&self, at: Instant) {
        let mut time = self.0.clone();
        let is_over = time.wait_for(|now| *now >= at).await.is_err();
        if is_over {
            // nobody moves the clock any more
            core::future::pending::<()>().await;
        }
    }
}

/// What the loop of the device needs of a bench, whether or not it tells who has a level.
trait Bench: WireWeaverAsyncApiBackend<Medium = ()> {
    /// `ARMING` of its generated server.
    const TABLE: &'static ArmTable;

    fn at_rest(arms: &'static Arms<PLACES>, refuses: Arc<AtomicBool>) -> Self;
    fn api_hash() -> ApiHashPair<'static>;
    fn image_facts() -> ImageFacts;
    /// Sends the observed properties that changed, at the time `now` of their own clock.
    async fn tell(&mut self, out: &mut impl EventOut, now: Micros<u64>);
    /// The host that observed is gone.
    fn forget_observers(&mut self);
}

/// Serves a `B` on the medium `tx` and `rx`, for ever.
async fn serve<B: Bench>((tx, rx): (DeviceTx, DeviceRx), clock: HandClock, refuses: Arc<AtomicBool>) {
    let mut config = LinkConfig::new(
        ARMED_TEST_DEVICE_FULL_GID,
        ARMED_TEST_DEVICE_WIRE_VERSION,
        B::api_hash(),
        B::image_facts(),
        ww_client_server::COMPACT_VERSION,
    );
    // the clock stands still between two steps of a test
    config.accumulation_time = Duration::ZERO;
    (config.ping_interval, config.peer_timeout) = (PING_INTERVAL, PEER_TIMEOUT);
    // one small table for each device of a test, as the `static` of a firmware
    let arms: &'static Arms<PLACES> = Box::leak(Box::new(Arms::new(B::TABLE)));
    let mut bench = B::at_rest(arms, refuses);
    let (mut scratch, mut events) = ([0; MESSAGE_LEN_MAX], [0; MESSAGE_LEN_MAX]);
    let mut server = Server::new(config, tx, rx, clock, &mut scratch, &mut events).with_arming(arms);
    let start = Start { cause: ResetCause::PowerOn, was_held: false };
    server.on_device_start(start, &mut bench).await;
    let mut now = Micros::new(0);
    loop {
        let ready = server.wait().await;
        let event = server.handle(ready, &mut bench).await;
        if event.is_some_and(|event| matches!(event.event, LinkEvent::Down(_))) {
            bench.forget_observers();
        }
        now += TURN;
        let mut out = server.sink();
        bench.tell(&mut out, now).await;
        // the next turn finds out when the host is gone
        out.sink.flush().await.ok();
    }
}

/// The handlers of a bench and its place in the server's loop; `observe` is what its server keeps of observations, if it
/// has any.
macro_rules! bench {
    ($Bench:ident { $($observe:ident: $Observe:ty)? }) => {
        struct $Bench {
            arms: &'static Arms<PLACES>,
            refuses: Arc<AtomicBool>,
            $($observe: $Observe,)?
        }

        impl $Bench {
            fn lifecycle_gate(&self) -> &Gate {
                self.arms.gate()
            }

            fn valid_indices_root_axis(&self) -> ValidIndices<'_> {
                ValidIndices::range_u32(0..AXES)
            }

            /// Takes a value, or refuses it once the test said so.
            fn write(&self) -> SetResult<CommonError<'static>> {
                if self.refuses.load(Ordering::SeqCst) {
                    return SetResult::SetError(CommonError::Busy);
                }
                Set
            }

            fn set_motor_enabled(&mut self, _cx: &mut Context<'_, impl EventOut>, _value: bool) -> SetResult<CommonError<'_>> {
                self.write()
            }

            fn get_motor_enabled(&mut self, _cx: &mut Context<'_, impl EventOut>) -> GetResult<bool, CommonError<'_>> {
                Value(false)
            }

            fn set_motor_brake(&mut self, _cx: &mut Context<'_, impl EventOut>, _value: bool) -> SetResult<CommonError<'_>> {
                self.write()
            }

            fn get_motor_brake(&mut self, _cx: &mut Context<'_, impl EventOut>) -> GetResult<bool, CommonError<'_>> {
                Value(true)
            }

            fn set_axis_enabled(
                &mut self,
                _cx: &mut Context<'_, impl EventOut>,
                _index_chain: [ResourceIndex; 1],
                _value: bool,
            ) -> SetResult<CommonError<'_>> {
                self.write()
            }

            fn get_axis_enabled(
                &mut self,
                _cx: &mut Context<'_, impl EventOut>,
                _index_chain: [ResourceIndex; 1],
            ) -> GetResult<bool, CommonError<'_>> {
                Value(false)
            }

            fn set_fan_on(&mut self, _cx: &mut Context<'_, impl EventOut>, _value: bool) -> SetResult<CommonError<'_>> {
                self.write()
            }

            fn get_fan_on(&mut self, _cx: &mut Context<'_, impl EventOut>) -> GetResult<bool, CommonError<'_>> {
                Value(true)
            }
        }

        impl WireWeaverAsyncApiBackend for $Bench {
            type Medium = ();
            type Lock = CriticalSectionRawMutex;

            async fn process_bytes<'a>(
                &mut self,
                origin: &CallContext,
                out: &mut EventQueue<'_, Self::Lock>,
                medium: (),
                data: &[u8],
                scratch: &'a mut [u8],
            ) -> Result<&'a [u8], ShrinkWrapError> {
                self.process_request_from(origin, data, scratch, out, medium).await
            }

            fn version(&self) -> FullVersion<'_> {
                ARMED_TEST_DEVICE_FULL_GID
            }

            fn levels(&mut self) -> Option<&mut dyn Levels> {
                Some(self)
            }
        }
    };
}

bench!(TellingBench { observe: telling::ObserveState });
bench!(SilentBench {});

impl TellingBench {
    fn observe_state(&mut self) -> &mut telling::ObserveState {
        &mut self.observe
    }

    /// The generated server reads the property `state` here.
    fn arming(&self) -> &Arms<PLACES> {
        self.arms
    }
}

impl Bench for TellingBench {
    const TABLE: &'static ArmTable = &telling::ARMING;

    fn at_rest(arms: &'static Arms<PLACES>, refuses: Arc<AtomicBool>) -> Self {
        Self {
            arms,
            refuses,
            observe: telling::ObserveState::new(Default::default()),
        }
    }

    fn api_hash() -> ApiHashPair<'static> {
        telling::api_hash()
    }

    fn image_facts() -> ImageFacts {
        telling::image_facts()
    }

    async fn tell(&mut self, out: &mut impl EventOut, now: Micros<u64>) {
        let mut buf = [0; MESSAGE_LEN_MAX];
        self.poll_properties(out, (), now.get(), &mut buf).await.expect("room for an update");
    }

    fn forget_observers(&mut self) {
        self.observe.reset();
    }
}

impl Bench for SilentBench {
    const TABLE: &'static ArmTable = &silent::ARMING;

    fn at_rest(arms: &'static Arms<PLACES>, refuses: Arc<AtomicBool>) -> Self {
        Self { arms, refuses }
    }

    fn api_hash() -> ApiHashPair<'static> {
        silent::api_hash()
    }

    fn image_facts() -> ImageFacts {
        silent::image_facts()
    }

    async fn tell(&mut self, _out: &mut impl EventOut, _now: Micros<u64>) {}

    fn forget_observers(&mut self) {}
}

const _: () = assert!(PLACES == silent::PLACES, "both benches have the same levels");

/// The generated server of [sw_hub_testkit_api::ArmedTestDevice], with `state`.
mod telling {
    // The generated code names this crate.
    use wire_weaver_client::ww_client_server;

    wire_weaver::ww_codegen!(
        sw_hub_testkit_api :: ArmedTestDevice for super::TellingBench,
        server = true,
        no_alloc = true,
        use_async = true,
        handler_model = "_=sync",
        method_model = "_=immediate",
        property_model = "_=get_set",
        hold_elements = 2,
        introspect = "no_docs",
    );
}

/// The generated server of [sw_hub_testkit_api::ArmedTestDevice], without `state`.
mod silent {
    // The generated code names this crate.
    use wire_weaver_client::ww_client_server;

    wire_weaver::ww_codegen!(
        sw_hub_testkit_api :: ArmedTestDevice for super::SilentBench,
        server = true,
        no_alloc = true,
        use_async = true,
        handler_model = "_=sync",
        method_model = "_=immediate",
        property_model = "_=get_set",
        hold_elements = 2,
        introspect = "no_docs",
        omit = ["motor.arming.state", "axis.arming.state", "fan.arming.state"],
    );
}
