//! What a person reads of a command.

use crate::table::Table;
use sw_api_types::Effects;

/// The help of one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Help {
    /// Its path.
    pub path: String,
    /// Its docs.
    pub docs: String,
    /// Its effects.
    pub effects: Effects,
}

/// The help of the command `path` names.
#[must_use]
pub fn help(path: &str, table: &Table) -> Option<Help> {
    let command = table.command(path)?;
    let docs: Vec<&str> = command.item.docs.iter().map(|line| line.strip_prefix(' ').unwrap_or(line)).collect();
    Some(Help {
        path: command.path.clone(),
        docs: docs.join("\n"),
        effects: command.effects,
    })
}
