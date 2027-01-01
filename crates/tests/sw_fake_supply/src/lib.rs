//! A fake bench supply in memory with a part for each control of a panel: numbers and a switch to set, values to observe, a
//! call that loses something, and a restart.
//!
//! It mounts like the fakes of `sw_fake_device` and shares their helpers.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use sw_fake_device::{cached_api, changes, fake_device};
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ItemStream};
use ww_api::prelude::*;
use ww_self::ApiBundleOwned;
use ww_si::prefix::Milli;
use ww_si::units::{Ampere, Item, Volt};
use ww_si::{Count, Fixed};

ww_codegen!(crate::FakeSupplyApi, bundle = "no_docs");

/// A bench supply.
#[ww_api_root]
#[effect(read)]
pub trait FakeSupplyApi {
    /// The output.
    ww_impl!(output: OutputApi);
    /// Starts the firmware again.
    #[effect(reset)]
    fn restart();
}

/// The output of the supply.
#[ww_trait(local = "Output")]
#[effect(read)]
pub trait OutputApi {
    /// The voltage it holds.
    #[effect(actuate)]
    property!(rw+observe voltage: Fixed<Volt, Milli, u32>);
    /// The most current it gives.
    #[effect(actuate)]
    property!(rw+observe current_limit: Fixed<Ampere, Milli, u32>);
    /// Whether the output is on.
    #[effect(actuate)]
    property!(rw+observe enabled: bool);
    /// The voltage at the terminals.
    property!(ro+observe measured_voltage: Fixed<Volt, Milli, u32>);
    /// The current it gives.
    property!(ro+observe measured_current: Fixed<Ampere, Milli, u32>);
    /// Loses the log of its faults.
    #[effect(destructive)]
    fn clear_log();
}

mod local {
    wire_weaver::ww_codegen!(crate::FakeSupplyApi, local_trait = "FakeSupplyLocal");
}
use local::{FakeSupplyLocal, FakeSupplyLocalByPath, Output};

/// What the fake holds.
#[derive(Debug)]
struct State {
    voltage: watch::Sender<Fixed<Volt, Milli, u32>>,
    current_limit: watch::Sender<Fixed<Ampere, Milli, u32>>,
    enabled: watch::Sender<bool>,
    measured_voltage: watch::Sender<Fixed<Volt, Milli, u32>>,
    measured_current: watch::Sender<Fixed<Ampere, Milli, u32>>,
    restarts: AtomicU32,
    clears: AtomicU32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            voltage: watch::Sender::new(Fixed::new(5_000)),
            current_limit: watch::Sender::new(Fixed::new(1_000)),
            enabled: watch::Sender::new(false),
            measured_voltage: watch::Sender::new(Fixed::new(0)),
            measured_current: watch::Sender::new(Fixed::new(0)),
            restarts: AtomicU32::new(0),
            clears: AtomicU32::new(0),
        }
    }
}

impl Output for &State {
    async fn read_voltage(&self, _cx: &CallContext) -> Result<Fixed<Volt, Milli, u32>, Error> {
        Ok(*self.voltage.borrow())
    }

    async fn write_voltage(&self, _cx: &CallContext, voltage: Fixed<Volt, Milli, u32>) -> Result<(), Error> {
        self.voltage.send_replace(voltage);
        Ok(())
    }

    async fn observe_voltage(&self, _cx: &CallContext) -> Result<ItemStream<Fixed<Volt, Milli, u32>>, Error> {
        Ok(changes(&self.voltage))
    }

    async fn read_current_limit(&self, _cx: &CallContext) -> Result<Fixed<Ampere, Milli, u32>, Error> {
        Ok(*self.current_limit.borrow())
    }

    async fn write_current_limit(&self, _cx: &CallContext, limit: Fixed<Ampere, Milli, u32>) -> Result<(), Error> {
        self.current_limit.send_replace(limit);
        Ok(())
    }

    async fn observe_current_limit(&self, _cx: &CallContext) -> Result<ItemStream<Fixed<Ampere, Milli, u32>>, Error> {
        Ok(changes(&self.current_limit))
    }

    async fn read_enabled(&self, _cx: &CallContext) -> Result<bool, Error> {
        Ok(*self.enabled.borrow())
    }

    async fn write_enabled(&self, _cx: &CallContext, enabled: bool) -> Result<(), Error> {
        self.enabled.send_replace(enabled);
        Ok(())
    }

    async fn observe_enabled(&self, _cx: &CallContext) -> Result<ItemStream<bool>, Error> {
        Ok(changes(&self.enabled))
    }

    async fn read_measured_voltage(&self, _cx: &CallContext) -> Result<Fixed<Volt, Milli, u32>, Error> {
        Ok(*self.measured_voltage.borrow())
    }

    async fn observe_measured_voltage(&self, _cx: &CallContext) -> Result<ItemStream<Fixed<Volt, Milli, u32>>, Error> {
        Ok(changes(&self.measured_voltage))
    }

    async fn read_measured_current(&self, _cx: &CallContext) -> Result<Fixed<Ampere, Milli, u32>, Error> {
        Ok(*self.measured_current.borrow())
    }

    async fn observe_measured_current(&self, _cx: &CallContext) -> Result<ItemStream<Fixed<Ampere, Milli, u32>>, Error> {
        Ok(changes(&self.measured_current))
    }

    async fn clear_log(&self, _cx: &CallContext) -> Result<(), Error> {
        self.clears.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// The state as the generated root serves it.
struct Served(Arc<State>);

impl FakeSupplyLocal for Served {
    type Output<'a> = &'a State;

    fn output(&self) -> &State {
        &self.0
    }

    async fn restart(&self, _cx: &CallContext) -> Result<(), Error> {
        self.0.restarts.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// A fake device in memory that serves [FakeSupplyApi] with its model, as a mount backend.
pub struct FakeSupply {
    by_path: FakeSupplyLocalByPath<Served>,
    state: Arc<State>,
}

fake_device!(FakeSupply, FakeSupplyLocalByPath, Served, api);

impl FakeSupply {
    /// The voltage it was told to hold.
    pub fn voltage(&self) -> Fixed<Volt, Milli, u32> {
        *self.state.voltage.borrow()
    }

    /// Whether its output is on.
    pub fn is_enabled(&self) -> bool {
        *self.state.enabled.borrow()
    }

    /// Measures `voltage` and `current` from now on.
    pub fn measure(&self, voltage: Fixed<Volt, Milli, u32>, current: Fixed<Ampere, Milli, u32>) {
        self.state.measured_voltage.send_replace(voltage);
        self.state.measured_current.send_replace(current);
    }

    /// How many times it was started again.
    pub fn restarts(&self) -> Count<Item, u32> {
        Count::new(self.state.restarts.load(Ordering::SeqCst))
    }

    /// How many times its log was cleared.
    pub fn clears(&self) -> Count<Item, u32> {
        Count::new(self.state.clears.load(Ordering::SeqCst))
    }
}

/// The fake's model, decoded once.
fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    crate::cached_api(&API, &FAKE_SUPPLY_API_BUNDLE)
}
