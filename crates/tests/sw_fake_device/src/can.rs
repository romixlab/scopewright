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

/// One CAN bus.
#[derive(Debug)]
pub struct FakeCan {
    termination: Mutex<Termination>,
}

impl Default for FakeCan {
    fn default() -> Self {
        Self { termination: Mutex::new(Termination::Off) }
    }
}

impl FakeCan {
    /// The termination set last; [Termination::Off] at first.
    pub fn termination(&self) -> Termination {
        held(&self.termination)
    }
}

impl crate::local::Can for &FakeCan {
    async fn set_termination(&self, _cx: &CallContext, termination: Termination) -> Result<(), Error> {
        hold(&self.termination, termination);
        Ok(())
    }
}
