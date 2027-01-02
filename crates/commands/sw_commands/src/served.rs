//! The command API as callers reach it: behind its gate.

use crate::commands::Commands;
use crate::commands::api;
use crate::gate::Gate;
use std::sync::Arc;
use wire_weaver::authorize::Authorized;

/// The command API as callers reach it: [Commands] behind its [Gate].
pub type Served = Authorized<Commands, Arc<Gate>>;

impl Commands {
    /// The command API behind its gate: every call asks the actors first.
    pub fn served(self) -> Served {
        let gate = Arc::new(Gate::new(self.process.clone()));
        Authorized::new(self, gate).with_api(api())
    }
}
