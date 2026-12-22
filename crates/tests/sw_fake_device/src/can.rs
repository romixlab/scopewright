//! The fake's CAN buses: each keeps the termination set last, so the generic view's form of an enum that carries a
//! quantity meets a device that reads it as the typed client writes it.

use crate::{held, hold};
use std::sync::Mutex;
use wire_weaver::CallContext;
use wire_weaver::call::Error;
use ww_api::prelude::*;
use ww_si::Ohm;

/// How many CAN buses the fake has.
pub const CANS: usize = 1;

/// A CAN bus's termination resistor, as `ww_can_bus` declares it.
#[derive_shrink_wrap(borrowed, owned, derive(Copy, Clone, Debug, PartialEq), ww_repr = nib)]
pub enum Termination {
    /// No termination.
    Off,
    /// A resistor of this value across the bus.
    On(Ohm),
}

/// A CAN bus's settings set at once: a struct whose fields the view fills in one by one.
#[derive_shrink_wrap(borrowed, owned, derive(Copy, Clone, Debug, PartialEq))]
pub struct CanConfig {
    /// The termination resistor.
    pub termination: Termination,
    /// Only listens: never acknowledges a frame nor sends one.
    pub listen_only: bool,
}

/// One CAN bus.
#[derive(Debug)]
pub struct FakeCan {
    termination: Mutex<Termination>,
    listen_only: Mutex<bool>,
}

impl Default for FakeCan {
    fn default() -> Self {
        Self {
            termination: Mutex::new(Termination::Off),
            listen_only: Mutex::new(false),
        }
    }
}

impl FakeCan {
    /// The termination set last; [Termination::Off] at first.
    pub fn termination(&self) -> Termination {
        held(&self.termination)
    }

    /// Whether the bus only listens; `false` at first.
    pub fn listen_only(&self) -> bool {
        held(&self.listen_only)
    }
}

impl crate::local::Can for &FakeCan {
    async fn set_termination(&self, _cx: &CallContext, termination: Termination) -> Result<(), Error> {
        hold(&self.termination, termination);
        Ok(())
    }

    async fn configure(&self, _cx: &CallContext, config: CanConfig) -> Result<(), Error> {
        hold(&self.termination, config.termination);
        hold(&self.listen_only, config.listen_only);
        Ok(())
    }
}
