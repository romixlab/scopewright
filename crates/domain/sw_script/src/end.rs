//! What a run leaves on.

use crate::host::Op;
use crate::table::Table;
use sw_api_types::PATH_MAX;
use sw_script_api::{LEFT_ON_MAX, LeftOnOwned};
use ww_api::prelude::MaxLen;

/// What switches on, and what switches the same off.
const PAIRS: [(&str, &str); 4] = [("enable", "disable"), ("on", "off"), ("start", "stop"), ("connect", "disconnect")];

/// The command that takes back what `path` switched on, when `table` has one beside it that takes no arguments: it is
/// called as it stands.
#[must_use]
pub fn off_for(path: &str, table: &Table) -> Option<String> {
    let (area, name) = path.rsplit_once('.')?;
    let (_, off) = PAIRS.iter().find(|(on, _)| name == *on)?;
    let off = format!("{area}.{off}");
    table.command(&off).is_some_and(|command| command.params().is_empty()).then_some(off)
}

/// What a run switched on and not off again.
#[derive(Debug, Default)]
pub struct LeftOn(Vec<(String, String)>);

impl LeftOn {
    /// Notes that the run did `op` at `path`.
    pub fn did(&mut self, path: &str, op: &Op, table: &Table) {
        if !matches!(op, Op::Call(_)) {
            return;
        }
        self.0.retain(|(on, off)| off != path && on != path);
        if let Some(off) = off_for(path, table).filter(|_| self.0.len() < LEFT_ON_MAX) {
            self.0.push((path.to_owned(), off));
        }
    }

    /// The commands, each with the one that switches it off.
    #[must_use]
    pub fn list(&self) -> MaxLen<Vec<LeftOnOwned>, LEFT_ON_MAX> {
        let bounded = |path: &str| MaxLen::<String, PATH_MAX>::new(path.to_owned()).ok();
        let listed = self
            .0
            .iter()
            .filter_map(|(on, off)| Some(LeftOnOwned { path: bounded(on)?, off: bounded(off) }))
            .collect();
        MaxLen::new(listed).expect("no more than LEFT_ON_MAX are noted")
    }
}
