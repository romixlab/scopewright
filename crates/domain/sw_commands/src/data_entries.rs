//! `data.list`: the entries of the caller's project (DATA-1).
//!
//! What a list finds is [sw_entries]'s. Here is who calls, on which project, its scripts, and a thread that may wait for the
//! disk.

use crate::data_tables::TABLE_TASK;
use crate::process::Process;
use crate::scripts::ScriptsArea;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{ActorId, DataPathOwned, DataPlaceOwned, DataRoot};
use sw_data_api::{
    DataError, EntryInfoOwned, EntryKindOwned, EntryPageOwned, EntryQueryOwned, EntryStateOwned, KindFilter, OldItems, PathError, WallTime,
};
use sw_script_api::ScriptInfoOwned;
use sw_session_host::host::blocking;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::units::Byte;
use ww_si::{Count, Nanos};

/// What a command on data answers.
type Reply<T> = Result<T, CallError<DataError>>;

pub(crate) async fn list(
    process: &Arc<Process>,
    cx: &CallContext,
    query: EntryQueryOwned,
    after: Option<DataPathOwned>,
) -> Reply<EntryPageOwned> {
    let path_error = |why| CallError::Api(DataError::Path { why });
    if query.under.as_ref().is_some_and(|under| !is_folder(under)) {
        return Err(path_error(PathError::Malformed));
    }
    match query.place {
        DataPlaceOwned::Project => {}
        // TODO(DATA-8): list what this PC and the projects attached keep.
        DataPlaceOwned::Pc => return Ok(nothing()),
        DataPlaceOwned::Attached(_) | DataPlaceOwned::Unknown(_) => return Err(path_error(PathError::NoPlace)),
    }
    let session = process.session(cx)?;
    let scripts = if query.kind.is_none_or(|kind| kind == KindFilter::Scripts) {
        ScriptsArea::new(process).sized(cx).await?
    } else {
        Vec::new()
    };
    let scripts = scripts.iter().filter_map(|(info, size)| script(&session, info, *size)).collect();
    let store = Arc::clone(session.tapes().captures().store());
    let of = Arc::clone(&session);
    let read = move || of.entries.page(&store, &query, after.as_ref(), scripts);
    blocking(&*session.tasks, TABLE_TASK, read).await?.map_err(CallError::Api)
}

/// A page without an entry.
fn nothing() -> EntryPageOwned {
    EntryPageOwned {
        entries: MaxLen::default(),
        left_out: Count::new(0),
        next: None,
        old: OldItems::default(),
    }
}

/// Whether `under` is a folder a list may look in: a root alone, or one with folders after it.
fn is_folder(under: &DataPathOwned) -> bool {
    let path = under.0.as_str();
    let is_root = DataRoot::ALL.into_iter().any(|root| root.prefix().strip_suffix('/') == Some(path));
    is_root || DataRoot::split(path).is_some()
}

/// A script as an entry; `None` for a name no path can have.
fn script(session: &Session, info: &ScriptInfoOwned, size: Count<Byte, u64>) -> Option<EntryInfoOwned> {
    let path = format!("{}{}", DataRoot::Scripts.prefix(), info.name.as_str());
    let by_name = info.changed_by.and_then(|by| MaxLen::new(session.kept_name(by)).ok());
    Some(EntryInfoOwned {
        path: DataPathOwned(MaxLen::new(path).ok()?),
        kind: EntryKindOwned::Script {
            script: info.script,
            used_as: info.used_as,
            revision: info.revision,
        },
        size,
        state: EntryStateOwned::Whole,
        is_stale: false,
        is_from_outside: info.changed_by.is_none(),
        by: info.changed_by.unwrap_or(ActorId(0)),
        by_name,
        // TODO(DATA-1): a script tells no time of its last change yet.
        changed: WallTime::new(Nanos::new(0)),
    })
}
