//! `data.list`, `describe`, `versions` and `go_back`: the entries of the caller's project (DATA-1).
//!
//! What they find is [sw_entries]'s. Here is who calls, on which project, its scripts, and a thread that may wait for the
//! disk.

use crate::filled::{TABLE_TASK, changed, writes_as};
use crate::host::{DataHost, DataSession};
use crate::leaves;
use crate::leaves::GOING_BACK;
use crate::places;
use std::sync::Arc;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, DataRoot, EntryRef};
use sw_calls::caller;
use sw_data::seen::Lying;
use sw_data_api::{DataError, EntryDetailOwned, EntryInfoOwned, EntryPageOwned, EntryQueryOwned, KindFilter, PathError, VersionPageOwned};
use sw_data_jobs::JobSession;
use sw_script_api::ScriptInfoOwned;
use sw_scripts::ScriptedSession;
use sw_scripts::ScriptsArea;
use sw_session_host::host::blocking;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_si::Index;
use ww_si::units::Item;

/// What a command on data answers.
type Reply<T> = Result<T, CallError<DataError>>;

pub(crate) async fn list(
    process: &Arc<impl DataHost>,
    cx: &CallContext,
    query: EntryQueryOwned,
    after: Option<DataPathOwned>,
) -> Reply<EntryPageOwned> {
    let path_error = |why| CallError::Api(DataError::Path { why });
    if query.under.as_ref().is_some_and(|under| !sw_entries::is_folder(under)) {
        return Err(path_error(PathError::Malformed));
    }
    if query.place != DataPlaceOwned::Project {
        return places::list(&**process, cx, query, after).await;
    }
    let session = process.session_of(cx)?;
    let scripts = if query.kind.is_none_or(|kind| kind == KindFilter::Scripts) {
        scripts(process, &*session, cx).await?
    } else {
        Vec::new()
    };
    let store = Arc::clone(session.tapes().captures().store());
    let of = Arc::clone(&session);
    let read = move || of.entries().page(&store, &query, after.as_ref(), scripts);
    let page = blocking(&**session.tasks(), TABLE_TASK, read).await?.map_err(CallError::Api)?;
    Ok(EntryPageOwned { old: crate::settings::old_items(&**process, &*session), ..page })
}

/// The scripts of the project as entries.
async fn scripts(process: &Arc<impl DataHost>, session: &impl DataSession, cx: &CallContext) -> Reply<Vec<EntryInfoOwned>> {
    let scripts = ScriptsArea::new(process).sized(cx).await?;
    let entry = |(info, size): &(ScriptInfoOwned, _)| {
        let by_name = info.changed_by.map(|by| session.kept_name(by));
        sw_entries::script(info, *size, by_name.as_deref())
    };
    Ok(scripts.iter().filter_map(entry).collect())
}

pub(crate) async fn describe(
    process: &Arc<impl DataHost>,
    cx: &CallContext,
    at: DataRefOwned,
    from_column: Option<Index<Item, u32>>,
) -> Reply<EntryDetailOwned> {
    if at.place != DataPlaceOwned::Project {
        return places::describe(&**process, cx, at, from_column).await;
    }
    let session = process.session_of(cx)?;
    if at.path.0.starts_with(DataRoot::Scripts.prefix()) {
        let script = scripts(process, &*session, cx).await?.into_iter().find(|script| script.path == at.path);
        let nothing = CallError::Api(DataError::Path { why: PathError::NothingThere });
        return script.map(sw_entries::bare).ok_or(nothing);
    }
    let captures = session.tapes().captures().clone();
    let of = Arc::clone(&session);
    let modules = process.modules_in_use();
    let read = move || -> Result<EntryDetailOwned, DataError> {
        let store = captures.store();
        let mut told = of.entries().describe(store, &at.path, from_column)?;
        sw_recipes::add_lack(&mut told.stale, store, &modules, at.path.0.as_str());
        Ok(crate::derive::placed(&captures, told))
    };
    blocking(&**session.tasks(), TABLE_TASK, read).await?.map_err(CallError::Api)
}

pub(crate) async fn versions(
    process: &impl DataHost,
    cx: &CallContext,
    path: DataPathOwned,
    before: Option<EntryRef>,
) -> Reply<VersionPageOwned> {
    let session = process.session_of(cx)?;
    let store = Arc::clone(session.tapes().captures().store());
    let read = move || sw_entries::versions(&store, path.0.as_str(), before);
    blocking(&**session.tasks(), TABLE_TASK, read).await?.map_err(CallError::Api)
}

pub(crate) async fn go_back(process: &impl DataHost, cx: &CallContext, path: DataPathOwned, version: EntryRef) -> Reply<()> {
    let session = process.session_of(cx)?;
    let me = caller(process.actors(), cx)?;
    let actor = writes_as(&*session, me.id, me.kind);
    let store = Arc::clone(session.tapes().captures().store());
    let seen = leaves::held(process, cx, &*session, (GOING_BACK, path.0.as_str())).await?;
    let at = path.clone();
    let edit = move || {
        let at = at.0.as_str();
        sw_entries::go_back(&store, actor, at, version, |model| Lying::check(model, &[at], seen))
    };
    blocking(&**session.tasks(), TABLE_TASK, edit).await?.map_err(CallError::Api)?;
    changed(&*session, path.0.as_str());
    crate::settings::follow(process, &*session);
    sw_scripts::project_changed(process, &session, me.id).await;
    Ok(())
}
