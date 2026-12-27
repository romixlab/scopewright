//! [FakeMeter]: a third fake device, whose properties a host observes: numbers, a mode, a setting it also writes, and
//! one it only reads.

use std::sync::{Arc, OnceLock};
use tokio::sync::watch;
use wire_weaver::call::{Error, ErrorKind, ItemStream, item_stream};
use wire_weaver::shrink_wrap::UNib32;
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_api::prelude::*;
use ww_self::ApiBundleOwned;
use ww_si::Fixed;
use ww_si::prefix::Milli;
use ww_si::units::{Ampere, Volt};

ww_codegen!(crate::meter::FakeMeterApi, bundle = "no_docs");

/// A device that measures its rails.
#[ww_api_root]
#[effect(read)]
pub trait FakeMeterApi {
    /// The rails measured.
    ww_impl!(rail[]: RailApi);
    /// Where the meter takes its power from.
    property!(ro+observe supply: Supply);
    /// When a rail is switched off.
    #[effect(edit)]
    property!(rw+observe limits: Limits);
    /// The meter's number, never observed.
    property!(ro number: u32);
}

/// One rail.
#[ww_trait(local = "Rail")]
#[effect(read)]
pub trait RailApi {
    /// The rail's voltage.
    property!(ro+observe voltage: Fixed<Volt, Milli, u32>);
    /// The rail's current, which the device takes in samples.
    property!(ro+observe+batched current: Fixed<Ampere, Milli, i32>);
}

/// Where the meter takes its power from.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Supply {
    /// The host's USB port.
    Host,
    /// The jack.
    Jack,
}

/// When a rail is switched off.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Limits {
    /// Above this voltage.
    pub over: Fixed<Volt, Milli, u32>,
    /// Below this voltage.
    pub under: Fixed<Volt, Milli, u32>,
}

mod local {
    wire_weaver::ww_codegen!(crate::meter::FakeMeterApi, local_trait = "FakeMeterLocal");
}
use local::{FakeMeterLocal, FakeMeterLocalByPath, Rail};

/// How many rails the fake measures.
pub const RAILS: usize = 2;

/// The meter's number.
const NUMBER: u32 = 7;

/// One rail of the fake: a test sets what it measures.
#[derive(Debug)]
pub struct FakeRail {
    voltage: watch::Sender<Fixed<Volt, Milli, u32>>,
    current: watch::Sender<Fixed<Ampere, Milli, i32>>,
}

impl Default for FakeRail {
    fn default() -> Self {
        Self {
            voltage: watch::Sender::new(Fixed::new(0)),
            current: watch::Sender::new(Fixed::new(0)),
        }
    }
}

impl FakeRail {
    /// Measures `voltage` from now on.
    pub fn set_voltage(&self, voltage: Fixed<Volt, Milli, u32>) {
        self.voltage.send_replace(voltage);
    }

    /// Measures `current` from now on.
    pub fn set_current(&self, current: Fixed<Ampere, Milli, i32>) {
        self.current.send_replace(current);
    }

    /// How many observe its voltage now.
    pub fn voltage_observers(&self) -> usize {
        self.voltage.receiver_count()
    }
}

/// What the fake holds.
#[derive(Debug)]
struct State {
    rails: [FakeRail; RAILS],
    supply: watch::Sender<Supply>,
    limits: watch::Sender<Limits>,
}

impl Default for State {
    fn default() -> Self {
        let limits = Limits { over: Fixed::new(5_500), under: Fixed::new(4_500) };
        Self {
            rails: Default::default(),
            supply: watch::Sender::new(Supply::Host),
            limits: watch::Sender::new(limits),
        }
    }
}

/// The value `value` holds now, then each new one, until the fake is gone.
pub(crate) fn changes<T: Clone + Send + Sync + 'static>(value: &watch::Sender<T>) -> ItemStream<T> {
    let from = (value.subscribe(), true);
    item_stream(futures_lite::stream::unfold(from, |(mut values, first)| async move {
        if !first {
            values.changed().await.ok()?;
        }
        let value = values.borrow_and_update().clone();
        Some((Ok(value), (values, false)))
    }))
}

impl Rail for &FakeRail {
    async fn read_voltage(&self, _cx: &CallContext) -> Result<Fixed<Volt, Milli, u32>, Error> {
        Ok(*self.voltage.borrow())
    }

    async fn observe_voltage(&self, _cx: &CallContext) -> Result<ItemStream<Fixed<Volt, Milli, u32>>, Error> {
        Ok(changes(&self.voltage))
    }

    async fn read_current(&self, _cx: &CallContext) -> Result<Fixed<Ampere, Milli, i32>, Error> {
        Ok(*self.current.borrow())
    }

    async fn observe_current(&self, _cx: &CallContext) -> Result<ItemStream<Fixed<Ampere, Milli, i32>>, Error> {
        Ok(changes(&self.current))
    }
}

/// The state as the generated root serves it.
struct Served(Arc<State>);

impl FakeMeterLocal for Served {
    type Rail<'a> = &'a FakeRail;

    fn rail(&self, index: u32) -> Result<&FakeRail, Error> {
        let at = usize::try_from(index).map_err(|_| Error::from_kind(ErrorKind::BadIndex))?;
        self.0.rails.get(at).ok_or_else(|| Error::from_kind(ErrorKind::BadIndex))
    }

    async fn rail_valid_indices(&self, _cx: &CallContext) -> Result<ValidIndicesOwned, Error> {
        Ok(ValidIndicesOwned::List((0..RAILS as u32).map(UNib32).collect()))
    }

    async fn read_supply(&self, _cx: &CallContext) -> Result<Supply, Error> {
        Ok(*self.0.supply.borrow())
    }

    async fn observe_supply(&self, _cx: &CallContext) -> Result<ItemStream<Supply>, Error> {
        Ok(changes(&self.0.supply))
    }

    async fn read_limits(&self, _cx: &CallContext) -> Result<Limits, Error> {
        Ok(*self.0.limits.borrow())
    }

    async fn write_limits(&self, _cx: &CallContext, limits: Limits) -> Result<(), Error> {
        self.0.limits.send_replace(limits);
        Ok(())
    }

    async fn observe_limits(&self, _cx: &CallContext) -> Result<ItemStream<Limits>, Error> {
        Ok(changes(&self.0.limits))
    }

    async fn read_number(&self, _cx: &CallContext) -> Result<u32, Error> {
        Ok(NUMBER)
    }
}

/// A fake device in memory that serves [FakeMeterApi] with its model, as a mount backend.
pub struct FakeMeter {
    by_path: FakeMeterLocalByPath<Served>,
    state: Arc<State>,
}

fake_device!(FakeMeter, FakeMeterLocalByPath, Served, api);

impl FakeMeter {
    /// Its rails, as `rail[0]`, `rail[1]`.
    pub fn rails(&self) -> &[FakeRail; RAILS] {
        &self.state.rails
    }

    /// Takes its power from `supply` from now on.
    pub fn set_supply(&self, supply: Supply) {
        self.state.supply.send_replace(supply);
    }

    /// The limits in force.
    pub fn limits(&self) -> Limits {
        *self.state.limits.borrow()
    }
}

/// The fake's model, decoded once.
fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    crate::cached_api(&API, &FAKE_METER_API_BUNDLE)
}
