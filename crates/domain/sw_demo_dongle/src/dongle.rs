//! The demo's dongle: a mock that says it is a demo, with a phone on its plug, moved on by the session's clock.

use crate::fed::Backlog;
use crate::mount::{Mount, MountError};
use crate::script::{Act, Script};
use portwright_api::PdSource;
use portwright_mock::scene::Scene;
use portwright_mock::{MockHandle, MockState};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use sw_devices::{DemoDevice, DemoMaker, Found, Presence};
use tokio::sync::Mutex;
use wire_weaver::CallContext;
use wire_weaver::by_path::{PathAnswer, PathOp, decode, encode};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::prelude::{DeserializeShrinkWrapOwned, MaxLen};
use wire_weaver::slot::MountBackend;
use ww_dfu::{BootTarget, NodeInfoOwned};
use ww_gpio::IoPinEvent;
use ww_log::{DefmtEncoding, DefmtFramesOwned, DefmtInfoOwned};
use ww_si::{Ampere, Micros, Millis, Second};

/// The product the device list and every track of its sources show: not "portwright", so no role that waits for a
/// real dongle ever takes it.
pub const PRODUCT: &str = "portwright demo";
/// What its roles are named from: `demo0`.
const SHORT_NAME: &str = "demo";
/// Its serial number.
const SERIAL: &str = "DEMO";
/// Its label.
const LABEL: &str = "Demo, no hardware";
/// Where it is.
const LOCATION: &str = "this app, no hardware";
/// The build its log says it is: no firmware file has it, so no file reads the log wrongly.
const BUILD: &[u8] = b"portwright demo";

/// The scene's pin H3, PB5: its port and its number.
const H3: (usize, usize) = (1, 5);
/// The edges of H3.
const H3_EVENT: &str = "gpio[1].pin[3].event";
/// The frames of the log.
const FRAMES: &str = "device.log.frames";
/// The offer to the phone.
const PD_SOURCE: &str = "plug.pd.source";

/// Makes the demo's dongle.
#[derive(Debug, Default, Clone, Copy)]
pub struct DemoPortwright;

/// The running dongle.
struct Running {
    mount: Mount,
    /// The state of the mock, to change it.
    state: MockHandle,
    /// The scene's clock at the start.
    zero: Micros<u64>,
    /// The API it speaks, `crate@version`.
    api: String,
    bench: Mutex<Bench>,
    /// Lines logged so far.
    lines: AtomicU32,
}

/// How far the bench is.
struct Bench {
    now: Millis<u64>,
    script: Script,
}

impl Bench {
    /// Moves the bench on by `by`: the acts due in that time, and when it ends.
    fn plan(&mut self, by: Millis<u32>) -> (Vec<(Millis<u64>, Act)>, Millis<u64>) {
        self.now += Millis::new(u64::from(by.get()));
        let acts = core::iter::from_fn(|| self.script.next(self.now)).collect();
        (acts, self.now)
    }
}

impl DemoMaker for DemoPortwright {
    fn start(&self) -> BoxFuture<'_, Result<Arc<dyn DemoDevice>, Error>> {
        Box::pin(async {
            let running = Running::start().await.map_err(Error::internal)?;
            running.offer().await?;
            Ok(Arc::new(running) as Arc<dyn DemoDevice>)
        })
    }
}

/// The dongle at the start: a phone on its plug, and nothing in it that could pass for a real one.
fn state() -> MockState {
    let mut state = MockState {
        uid: *b"DEMO DONGLE ",
        serial: SERIAL.to_owned(),
        label: LABEL.to_owned(),
        firmware_name: PRODUCT.to_owned(),
        ..Scene::Phone.state()
    };
    // H3 is an input, so the signal on it can be seen
    if let Some(pin) = h3(&mut state) {
        pin.moder = 0;
    }
    state
}

/// The registers of H3.
fn h3(state: &mut MockState) -> Option<&mut portwright_api::PinState> {
    state.pins.get_mut(H3.0)?.get_mut(H3.1)
}

impl Running {
    /// Starts the mock and puts in what it lacks: edges, a log, and that it takes no update.
    async fn start() -> Result<Self, MountError> {
        let mount = Mount::start(state(), Millis::new(0), Backlog::Live).await?;
        mount.serve(H3_EVENT)?;
        mount.serve(FRAMES)?;
        let build_id = MaxLen::new(BUILD.to_vec()).map_err(|_long| MountError::Path(FRAMES.to_owned()))?;
        mount.answer("device.log.DEFMT", &DefmtInfoOwned { encoding: DefmtEncoding::Raw, build_id })?;
        let refused = Err::<(), _>(ww_dfu::Error::Unsupported);
        mount.answer_call("device.boot.reboot", &BootTarget::Updater, &refused)?;
        let mut node: NodeInfoOwned = read(&mount, "device.dfu.node.node", PathOp::Call(Vec::new())).await?;
        node.offers.boot_control = false;
        mount.answer("device.dfu.node.node", &node)?;
        let state = mount.mock().handle();
        let api = format!("portwright_api@{}", state.api_version().await);
        let zero = Micros::new(mount.mock().scene_clock().await.unwrap_or_default());
        let bench = Mutex::new(Bench { now: Millis::new(0), script: Script::new() });
        Ok(Self { mount, state, zero, api, bench, lines: AtomicU32::new(0) })
    }

    /// Offers the phone 5 V at 3 A over USB PD, which it takes.
    async fn offer(&self) -> Result<(), Error> {
        self.source(&PdSource::Source { max_current: Ampere::milli(3_000), sender_response: None }).await
    }

    /// Sets the PD source, as a client does.
    async fn source(&self, source: &PdSource) -> Result<(), Error> {
        let path = self.mount.path(PD_SOURCE).map_err(Error::internal)?;
        let write = PathOp::Write(encode(source)?);
        self.mount.api().request(&CallContext::local(), &path, write).await.map(drop)
    }

    /// Moves the mock's clock to `at`. A call that takes time on the device, such as a power cycle, put it ahead: then
    /// it waits.
    async fn play_to(&self, at: Millis<u64>) {
        let due = self.zero.get() + at.get() * 1_000;
        let now = self.mount.mock().scene_clock().await.unwrap_or(due);
        self.mount.mock().play(core::time::Duration::from_micros(due.saturating_sub(now))).await;
    }

    /// Lets `act` happen now.
    async fn act(&self, act: Act) -> Result<(), Error> {
        match act {
            Act::Press => self.state.with(MockState::press_button).await,
            Act::Release => self.state.with(MockState::release_button).await,
            Act::Flip => self.flip().await?,
            Act::Log => self.log(self.lines.fetch_add(1, Ordering::Relaxed)).await?,
            Act::Replug => {
                let source = self.state.with(|state| state.pd_source.clone()).await;
                // the person may have taken the offer back: then the phone stays without
                if !matches!(source, PdSource::Off) {
                    self.source(&source).await?;
                }
            }
        }
        Ok(())
    }

    /// Changes the level on H3 while the pin is an input, and tells the edge.
    async fn flip(&self) -> Result<(), Error> {
        let level = self.state.with(|state| {
            let pin = h3(state).filter(|pin| pin.moder == 0)?;
            pin.input = !pin.input;
            Some(pin.input)
        });
        let edge = match level.await {
            Some(true) => IoPinEvent::RisingEdge,
            Some(false) => IoPinEvent::FallingEdge,
            None => return Ok(()),
        };
        self.mount.feed(H3_EVENT, Some(self.time().await?), &edge).map_err(Error::internal)
    }

    /// Logs line `line`: a frame of defmt, the index of its text and the number of the line.
    async fn log(&self, line: u32) -> Result<(), Error> {
        let text = u16::from(line % 4 == 3) + 1;
        let frame = [&text.to_le_bytes()[..], &line.to_le_bytes()].concat();
        let bytes = MaxLen::new(frame).map_err(|_long| Error::internal("a frame of the demo's log is too long"))?;
        self.mount
            .feed(FRAMES, Some(self.time().await?), &DefmtFramesOwned { bytes })
            .map_err(Error::internal)
    }

    /// The device's clock, which stamps its readings.
    async fn time(&self) -> Result<Second, Error> {
        read(&self.mount, "clock.now", PathOp::Call(Vec::new())).await.map_err(Error::internal)
    }
}

/// What `mount` answers to `op` at `path`.
async fn read<T: DeserializeShrinkWrapOwned>(mount: &Mount, path: &str, op: PathOp) -> Result<T, MountError> {
    let wire = mount.path(path)?;
    let answer = mount.api().request(&CallContext::local(), &wire, op).await;
    answer.and_then(PathAnswer::into_bytes).and_then(|bytes| decode(&bytes)).map_err(MountError::Encode)
}

impl DemoDevice for Running {
    fn found(&self) -> Found {
        Found {
            key: String::new(),
            product: PRODUCT.to_owned(),
            short_name: Some(SHORT_NAME.to_owned()),
            board: None,
            serial: SERIAL.to_owned(),
            api: Some(self.api.clone()),
            presence: Presence::Present,
            location: Some(LOCATION.to_owned()),
            firmware: Some(format!("{PRODUCT}, no real firmware")),
            route: None,
            holder: None,
        }
    }

    fn api(&self) -> Arc<dyn MountBackend> {
        self.mount.api()
    }

    fn advance(&self, by: Millis<u32>) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move {
            // The lock is for the plan alone; one task moves the time on, so no two plans play at once.
            let (acts, until) = self.bench.lock().await.plan(by);
            for (at, act) in acts {
                self.play_to(at).await;
                self.act(act).await?;
            }
            self.play_to(until).await;
            Ok(())
        })
    }
}
