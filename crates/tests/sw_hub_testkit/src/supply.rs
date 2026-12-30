//! The simulated bench supply of wire_weaver behind a hub: two channels, each a level a program can hold (SCR-10).

use crate::Running;
use bench_supply::{BenchSupply, ChannelHolds};
pub use bench_supply_api::Voltage;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tests_common::{TestDevice, TestProcessEventsAsync};
use wire_weaver::CallContext;
use wire_weaver::lifecycle::{CheckError, Event, Level, Levels, Place, SafeValue, Step};
use wire_weaver::prelude::{DeserializeShrinkWrap as _, EventOut, UNib32};
use wire_weaver::shrink_wrap::Error as ShrinkWrapError;
use wire_weaver_client::ww_client_server::extended::ExtendedKind;
use wire_weaver_client::ww_client_server::hold::HoldOp;
use wire_weaver_client::ww_client_server::{Request, RequestKind};
use ww_device::lifecycle::HoldTable;

/// How the supply takes holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupplyKind {
    /// As its API says: 2 s from the last sign of life.
    Holds,
    /// It knows no holds, as firmware of before.
    Older,
    /// It takes a hold and refuses every value it is to write by itself.
    RefusesValues,
}

struct Server {
    supply: bench_supply::Server,
    /// Who holds which channel; the supply has the same table.
    holds: &'static ChannelHolds,
    kind: SupplyKind,
}

impl Server {
    /// A supply that serves holds, as `kind` says. Its table is never freed, one for each supply of a test.
    fn new(kind: SupplyKind) -> Self {
        let holds: &'static ChannelHolds = Box::leak(Box::new(ChannelHolds::new()));
        Self { supply: bench_supply::Server::with_holds(holds), holds, kind }
    }
}

impl TestProcessEventsAsync for Server {
    type Medium = ();

    async fn process_request_from<'a>(
        &mut self,
        origin: &CallContext,
        bytes: &[u8],
        scratch: &'a mut [u8],
        out: &mut impl EventOut,
        medium: (),
    ) -> Result<&'a [u8], ShrinkWrapError> {
        self.supply.process_request_from(origin, bytes, scratch, out, medium).await
    }

    fn holds(&self) -> Option<&'static dyn HoldTable> {
        if self.kind == SupplyKind::Older { None } else { Some(self.holds) }
    }

    fn levels(&mut self) -> Option<&mut dyn Levels> {
        match self.kind {
            SupplyKind::Holds => Some(&mut self.supply),
            SupplyKind::Older => None,
            SupplyKind::RefusesValues => Some(self),
        }
    }
}

/// The supply's own levels, but for the check of a value.
impl Levels for Server {
    fn levels(&self) -> &'static [Level] {
        Levels::levels(&self.supply)
    }

    fn forget(&mut self, place: Place) {
        self.supply.forget(place);
    }

    fn step(&mut self, place: Place, event: Event, now: wire_weaver::lifecycle::Instant) -> Step {
        self.supply.step(place, event, now)
    }

    fn safe_value<'b>(
        &mut self,
        place: Place,
        event: Event,
        index: usize,
        path: &'b mut [UNib32],
        value: &'b mut [u8],
    ) -> Result<Option<SafeValue<'b>>, ShrinkWrapError> {
        self.supply.safe_value(place, event, index, path, value)
    }

    fn check(&self, _path: &[UNib32], _value: &[u8]) -> Result<(), CheckError> {
        Err(CheckError::NotByItself)
    }
}

/// A running hub with the bench supply behind it. A channel's output gives power only above 0 V.
pub struct SupplyHub {
    key: String,
    hub: Running,
    /// Serves until dropped.
    device: TestDevice,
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
        let device = tests_common::start_device_async(
            name,
            Server::new(kind),
            bench_supply_api::BENCH_SUPPLY_FULL_GID,
            bench_supply_api::BENCH_SUPPLY_WIRE_VERSION,
            tests_common::api!(bench_supply::api_impl),
        );
        let key = format!("inproc:{}", device.path());
        Self { key, hub: Running::start(), device }
    }

    /// Where the hub listens.
    #[must_use]
    pub fn socket(&self) -> PathBuf {
        self.hub.socket()
    }

    /// The hub's key of the supply.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The supply hears nothing any more, no sign of life either, or hears again, as over a broken line.
    pub fn is_out_of_reach(&self, is_out: bool) {
        // before the supply's own part, which answers a hold
        self.device.filter_requests(move |_request| is_out);
    }

    /// The next sign of life of a hold gets lost on its way. How many came through after it is counted.
    pub fn loses_a_sign(&self) -> Arc<AtomicUsize> {
        let after = Arc::new(AtomicUsize::new(0));
        let (counted, mut is_lost) = (after.clone(), false);
        self.device.filter_requests(move |bytes| {
            let is_sign = Request::from_ww_bytes(bytes).is_ok_and(|request| match &request.kind {
                RequestKind::Extended { op } => matches!(op.read(), Ok(ExtendedKind::Hold { op: HoldOp::Feed { .. } })),
                _ => false,
            });
            if !is_sign {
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

    /// Another program connected to the supply.
    ///
    /// # Panics
    ///
    /// When it cannot connect.
    pub async fn program(&self) -> BenchSupply {
        let socket = self.socket().to_str().expect("a scratch folder has a path in UTF-8").to_owned();
        let supply = BenchSupply::config(|c| c.hub_device_at(socket.clone(), self.key.as_str()).resolver(tests_common::resolver()));
        supply.connect().await.expect("the hub shares the supply")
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
