//! One program of a tile, told from those that run in the same tile after it.

use super::{Agents, Number, Table, locked};
use crate::TileId;
use std::sync::{Arc, Mutex, Weak};

/// The program that ran in a tile when this was made: another one started there later is another run.
#[derive(Debug, Clone)]
pub struct AgentRun {
    /// Weak: a run keeps no program of an app that is gone.
    table: Weak<Mutex<Table>>,
    number: Number,
}

impl AgentRun {
    /// Whether that program still runs.
    pub fn is_running(&self) -> bool {
        let Some(table) = self.table.upgrade() else { return false };
        locked(&table).numbered(self.number).is_some_and(|entry| !entry.is_over)
    }
}

impl Agents {
    /// The program that runs in `tile` now; `None` when none does.
    pub fn run(&self, tile: TileId) -> Option<AgentRun> {
        let number = self.running(tile, |entry| entry.number)?;
        Some(AgentRun { table: Arc::downgrade(&self.table), number })
    }
}
