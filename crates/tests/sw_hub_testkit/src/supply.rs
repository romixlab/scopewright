//! The simulated bench supply of wire_weaver behind a hub: two channels, each a level a program can arm (SCR-10).

use crate::{ANSWER_MAX, Running};
use bench_supply::{BenchSupply, ChannelArms, ChannelHolds, api_impl, link_config};
pub use bench_supply_api::Voltage;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use tokio::runtime::Builder;
use tokio::sync::oneshot;
use wire_weaver::lifecycle::{ResetCause, Start};
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned as _;
use wire_weaver_client::hub::HubClient;
use wire_weaver_client::in_process::{self, DeviceRx, DeviceTx, TokioClock};
use wire_weaver_client::ww_client_server::{PathKindOwned, RequestKindOwned, RequestOwned};
use ww_arming::{ArmState, calls};
pub use ww_arming::{End, Ended};
use ww_device::timed::TimedRequests;
use ww_device::ww_link::Kind;
use ww_device::{Addressed, MessageRx, Server};

/// The longest message the supply takes and writes.
const MESSAGE_LEN_MAX: usize = 1_024;
/// The longest update of an observed property.
const UPDATE_LEN_MAX: usize = 64;

/// How the supply guards its channels. Its API is the same each time: a program can arm a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupplyKind {
    /// As its API says: 2 s from the last ping, then the output goes off.
    Arms,
    /// It serves the holds of before, and refuses every arming.
    HoldsOnly,
    /// It serves neither.
    Neither,
}

/// Says of each request to the supply whether it gets lost on its way.
type Loses = Box<dyn FnMut(&[u8]) -> bool + Send>;

/// The line to the supply, as the test left it.
#[derive(Clone)]
struct Line(Arc<Mutex<Loses>>);

impl Line {
    fn whole() -> Self {
        let loses: Loses = Box::new(|_request: &[u8]| false);
        Self(Arc::new(Mutex::new(loses)))
    }

    fn loses(&self) -> MutexGuard<'_, Loses> {
        self.0.lock().expect("a panic while the line was held poisoned it")
    }

    fn set(&self, loses: impl FnMut(&[u8]) -> bool + Send + 'static) {
        *self.loses() = Box::new(loses);
    }
}

/// What arrives at the supply over a [Line]: in front of the server, which answers a ping itself.
struct FromLine {
    rx: DeviceRx,
    line: Line,
    /// The message at hand came through: it is waited for again before it is consumed.
    is_through: bool,
}

impl MessageRx for FromLine {
    type Error = <DeviceRx as MessageRx>::Error;
    type Key = <DeviceRx as MessageRx>::Key;

    async fn wait_message(&mut self) -> Result<(), Self::Error> {
        loop {
            self.rx.wait_message().await?;
            let is_lost = !self.is_through
                && self
                    .rx
                    .message()
                    .is_some_and(|(_, kind, request)| kind == Kind::Data0 as u8 && (*self.line.loses())(request));
            if !is_lost {
                self.is_through = true;
                return Ok(());
            }
            self.rx.consume();
        }
    }

    fn message(&self) -> Option<(Self::Key, u8, &[u8])> {
        self.rx.message()
    }

    fn addressed(&self) -> Addressed {
        self.rx.addressed()
    }

    fn consume(&mut self) {
        self.is_through = false;
        self.rx.consume();
    }

    async fn wait_connected(&mut self) {
        self.rx.wait_connected().await;
    }

    fn reset(&mut self) {
        self.is_through = false;
        self.rx.reset();
    }

    fn max_message_len(&self) -> usize {
        self.rx.max_message_len()
    }
}

/// Whether `request` is a ping of an armed channel.
fn is_ping(request: &[u8]) -> bool {
    let Ok(RequestOwned {
        path_kind: PathKindOwned::Absolute { path },
        kind: RequestKindOwned::Call { .. },
        ..
    }) = RequestOwned::from_ww_bytes_owned(request)
    else {
        return false;
    };
    // the channels, an index, the trait in it, the method: nothing else in a channel lies so deep
    matches!(&path[..], [_, _, _, method] if method.get().0 == calls::PING)
}

/// The loop of the supply, as its own example runs it.
async fn run<Q: TimedRequests>(mut server: Server<'_, DeviceTx, FromLine, TokioClock, (), 1, Q>, mut supply: bench_supply::Server) {
    loop {
        let ready = server.wait().await;
        server.handle(ready, &mut supply).await;
        let mut update = [0; UPDATE_LEN_MAX];
        let now = server.now();
        // a host that is gone observes nothing
        supply.poll_properties(&mut server.sink(), (), now.as_micros(), &mut update).await.ok();
    }
}

/// Serves a supply that guards its channels as `kind` says, for ever.
async fn serve(kind: SupplyKind, tx: DeviceTx, rx: FromLine) {
    let (mut scratch, mut events) = ([0; MESSAGE_LEN_MAX], [0; MESSAGE_LEN_MAX]);
    let server = Server::new(link_config(), tx, rx, TokioClock::new(), &mut scratch, &mut events);
    let start = Start { cause: ResetCause::PowerOn, was_held: false };
    // one small table for each supply of a test, as the `static` of a firmware
    match kind {
        SupplyKind::Arms => {
            let arms: &'static ChannelArms = Box::leak(Box::new(ChannelArms::new(&api_impl::ARMING)));
            let (mut server, mut supply) = (server.with_arming(arms), bench_supply::Server::with_arms(arms));
            server.on_device_start(start, &mut supply).await;
            run(server, supply).await;
        }
        SupplyKind::HoldsOnly => {
            let holds: &'static ChannelHolds = Box::leak(Box::new(ChannelHolds::new()));
            let (mut server, mut supply) = (server.with_lifecycle(holds), bench_supply::Server::with_holds(holds));
            server.on_device_start(start, &mut supply).await;
            run(server, supply).await;
        }
        SupplyKind::Neither => run(server, bench_supply::Server::new()).await,
    }
}

/// A running hub with the bench supply behind it. A channel's output gives power only above 0 V.
pub struct SupplyHub {
    key: String,
    hub: Running,
    line: Line,
    /// Ends the supply's thread when dropped.
    _stop: oneshot::Sender<()>,
}

/// What a channel of the supply is set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output {
    /// Whether its output is on.
    pub is_on: bool,
    /// Its limit, 1 mV a step.
    pub voltage_limit: Voltage,
}

impl SupplyHub {
    /// Starts a hub on the running tokio runtime with a supply named `name`, unique in the test's process.
    ///
    /// # Panics
    ///
    /// When the hub's directory or socket could not be made.
    #[must_use]
    pub fn start(name: &str, kind: SupplyKind) -> Self {
        tests_common::api!(bench_supply::api_impl).seed();
        // registered before the hub looks for it
        let (tx, rx) = in_process::device(name, MESSAGE_LEN_MAX);
        let line = Line::whole();
        let rx = FromLine { rx, line: line.clone(), is_through: false };
        let (stop, stopped) = oneshot::channel::<()>();
        thread::spawn(move || {
            let runtime = Builder::new_current_thread().enable_all().build().expect("a runtime for the supply");
            runtime.block_on(async {
                tokio::select! {
                    () = serve(kind, tx, rx) => {}
                    // dropped, never sent
                    _ = stopped => {}
                }
            });
        });
        Self {
            key: format!("inproc:{name}"),
            hub: Running::start(),
            line,
            _stop: stop,
        }
    }

    /// Where the hub listens.
    #[must_use]
    pub fn socket(&self) -> PathBuf {
        self.hub.socket()
    }

    fn socket_text(&self) -> String {
        self.socket().to_str().expect("a scratch folder has a path in UTF-8").to_owned()
    }

    /// The hub's key of the supply.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The supply hears nothing any more, no ping either, or hears again, as over a broken line.
    pub fn is_out_of_reach(&self, is_out: bool) {
        self.line.set(move |_request| is_out);
    }

    /// Every ping gets lost on its way from now on; all else comes through.
    pub fn loses_the_pings(&self) {
        self.line.set(is_ping);
    }

    /// The next ping gets lost on its way. How many came through after it is counted.
    pub fn loses_a_ping(&self) -> Arc<AtomicUsize> {
        let after = Arc::new(AtomicUsize::new(0));
        let (counted, mut is_lost) = (after.clone(), false);
        self.line.set(move |request| {
            if !is_ping(request) {
                return false;
            }
            if is_lost {
                counted.fetch_add(1, Ordering::SeqCst);
                return false;
            }
            is_lost = true;
            true
        });
        after
    }

    /// Another program connected to the supply. A busy PC may take its time to answer.
    ///
    /// # Panics
    ///
    /// When it cannot connect.
    pub async fn program(&self) -> BenchSupply {
        let socket = self.socket_text();
        let supply = BenchSupply::config(|c| {
            c.hub_device_at(socket.clone(), self.key.as_str())
                .link_setup_timeout(ANSWER_MAX.into())
                .resolver(tests_common::resolver())
        });
        supply.connect().await.expect("the hub shares the supply")
    }

    /// A person disarms the one level a program has armed, over the program's head, as `ww hub` does.
    ///
    /// # Panics
    ///
    /// When the hub does not list exactly one level as armed, or does not end its arming.
    pub async fn a_person_disarms(&self) {
        let socket = self.socket_text();
        let hub = HubClient::config(|c| c.hub_api_at(socket.clone())).connect().await.expect("the hub answers");
        let armed = hub.armed().list(self.key.clone()).call().await.expect("the hub lists what is armed");
        assert_eq!(armed.len(), 1, "one level is armed: {armed:?}");
        let entry = armed.first().expect("counted above");
        hub.armed().disarm(self.key.clone(), entry.id).call().await.expect("the supply hears it");
    }

    /// Why the last arming of `channel` ended, as the supply tells it; `None` while it is armed, and before the first one.
    ///
    /// # Panics
    ///
    /// When the supply does not answer, as one that serves no arming.
    pub async fn last_end(&self, channel: u32) -> Option<Ended> {
        let program = self.program().await;
        let state = program.channel(channel).arming().read_state().read().await.expect("the supply answers");
        match state {
            ArmState::Ended { end, .. } => Some(end.why),
            ArmState::Free | ArmState::Armed { .. } => None,
            ArmState::Unknown(_) => unreachable!("the supply is built with this crate's own definition"),
        }
    }

    /// What `channel` is set to, as another program reads it.
    ///
    /// # Panics
    ///
    /// When the supply does not answer.
    pub async fn output(&self, channel: u32) -> Output {
        output(&self.program().await, channel).await
    }

    /// What `channel` is set to once its output is off.
    ///
    /// # Panics
    ///
    /// When the supply does not answer.
    pub async fn off(&self, channel: u32) -> Output {
        let program = self.program().await;
        loop {
            let output = output(&program, channel).await;
            if !output.is_on {
                return output;
            }
        }
    }

    /// Stops the hub.
    ///
    /// # Panics
    ///
    /// When the hub ended in another way than asked to.
    pub async fn stop(self) {
        self.hub.stop().await;
    }
}

async fn output(supply: &BenchSupply, channel: u32) -> Output {
    let channel = supply.channel(channel);
    Output {
        is_on: channel.read_output_on().read().await.expect("the supply answers"),
        voltage_limit: channel.read_voltage_limit().read().await.expect("the supply answers"),
    }
}
