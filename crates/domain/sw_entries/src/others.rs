//! What a caller lists beside the paths of the store: the scripts, and a page without an entry.

use crate::page::short;
use sw_api_types::{ActorId, DataPathOwned, DataRoot};
use sw_data_api::{EntryInfoOwned, EntryKindOwned, EntryPageOwned, EntryStateOwned, OldItems, WallTime};
use sw_script_api::ScriptInfoOwned;
use ww_api::prelude::MaxLen;
use ww_si::units::Byte;
use ww_si::{Count, Nanos};

/// A page without an entry.
#[must_use]
pub fn nothing() -> EntryPageOwned {
    EntryPageOwned {
        entries: MaxLen::default(),
        left_out: Count::new(0),
        next: None,
        old: OldItems::default(),
    }
}

/// Whether `under` is a folder a list may look in: a root alone, or one with folders after it.
#[must_use]
pub fn is_folder(under: &DataPathOwned) -> bool {
    let path = under.0.as_str();
    let is_root = DataRoot::ALL.into_iter().any(|root| root.prefix().strip_suffix('/') == Some(path));
    is_root || DataRoot::split(path).is_some()
}

/// A script of `size` as an entry, changed last by the actor called `by_name`; `None` for a name no path can have.
#[must_use]
pub fn script(info: &ScriptInfoOwned, size: Count<Byte, u64>, by_name: Option<&str>) -> Option<EntryInfoOwned> {
    let path = format!("{}{}", DataRoot::Scripts.prefix(), info.name.as_str());
    Some(EntryInfoOwned {
        path: DataPathOwned(MaxLen::new(path).ok()?),
        kind: EntryKindOwned::Script {
            script: info.script,
            used_as: info.used_as,
            revision: info.revision,
            is_old: info.is_old,
        },
        size,
        state: EntryStateOwned::Whole,
        is_stale: false,
        is_from_outside: Some(info.changed_by.is_none()),
        by: info.changed_by.unwrap_or(ActorId(0)),
        by_name: by_name.map(short),
        // TODO(DATA-1): a script tells no time of its last change yet.
        changed: WallTime::new(Nanos::new(0)),
    })
}
