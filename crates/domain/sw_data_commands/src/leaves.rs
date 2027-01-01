//! What let a call on data run, looked for by its command (DATA-9): the mark of what lies there now must be the one the gate
//! left ([crate::shown]). What changed in between runs on no yes.

use crate::filled::{Reply, TABLE_TASK};
use crate::host::{DataHost, DataSession};
use std::sync::Arc;
use sw_api_types::{ActorInfoOwned, ActorKind};
use sw_calls::{Binding, BindingKey};
use sw_capture::eventfull_store::Store;
use sw_data::files::{Giver, Leave};
use sw_data::seen::{Coming, Let, Lying, Mark};
use sw_data_api::{DataError, NewPartOwned, PathError};
use sw_session_host::calls::connection;
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::CallError;
use ww_si::Bytes;

/// The command that puts a file into the project, part by part.
pub const PUTTING: &str = "data.put_file";

/// Takes a file on disk in, which may be as large.
pub const IMPORTING: &str = "data.import";

/// Changes what is said of an entry, or its path.
pub(crate) const SETTING: &str = "data.set";

/// Makes a table or a grid.
pub(crate) const CREATING: &str = "data.create";

/// Makes one with all its cells.
pub(crate) const CREATING_WHOLE: &str = "data.create_whole";

/// Makes a table from a span of a track.
pub(crate) const DERIVING: &str = "data.derive";

/// Puts an older version in the place of the one there.
pub(crate) const GOING_BACK: &str = "data.go_back";

/// Sets a setting of the project, or takes it out.
pub(crate) const CHANGING_A_SETTING: &str = "data.set_setting";

/// Keeps a recipe.
pub(crate) const KEEPING_A_RECIPE: &str = "data.recipes.put";

/// Runs one and keeps what it made.
pub(crate) const RUNNING_A_RECIPE: &str = "data.recipes.run";

/// Runs one on many tables and keeps a summary of them.
pub(crate) const RUNNING_ON_EACH: &str = "data.recipes.run_each";

/// Copies entries to this PC.
pub(crate) const KEEPING_ON_PC: &str = "data.keep_on_pc";

/// Copies entries of this PC, or of a place attached, into the project.
pub(crate) const TAKING_FROM_PC: &str = "data.take_from_pc";

/// Whether a call of one who is no person takes the place of an entry only as it lay there when the call was let.
pub(crate) fn is_held(process: &impl DataHost) -> bool {
    locked(process.data_rules()).remove
}

/// Who gives a part of a file: the caller of `cx`, who is `me`.
pub(crate) fn giver(cx: &CallContext, me: &ActorInfoOwned) -> Giver {
    Giver {
        connection: u64::from(connection(cx).0),
        actor: me.id,
        is_person: me.kind == ActorKind::Person,
    }
}

/// What let the caller of `cx` give `part`.
pub(crate) async fn put_leave(process: &impl DataHost, cx: &CallContext, session: &impl DataSession, part: &NewPartOwned) -> Reply<Leave> {
    let path = part.path.0.as_str();
    let over = if part.replace && part.is_last {
        seen(process, cx, session, path).await?
    } else {
        None
    };
    let end = part.at.saturating_add(sw_data::files::adds(part));
    let coming = Coming { path, at: part.at, end, whole: part.whole, over };
    came(process, cx, PUTTING, coming)
}

/// What let the caller of `cx` import a file of `size` to `path`.
pub(crate) async fn import_leave(
    process: &impl DataHost,
    cx: &CallContext,
    session: &impl DataSession,
    (path, replace, size): (&str, bool, Bytes<u64>),
) -> Reply<Leave> {
    let over = if replace { seen(process, cx, session, path).await? } else { None };
    came(process, cx, IMPORTING, Coming { path, at: Bytes::new(0), end: size, whole: None, over })
}

/// What let the caller of `cx` have `coming` in by the call at `command`. A person needs no leave.
fn came(process: &impl DataHost, cx: &CallContext, command: &str, coming: Coming<'_>) -> Reply<Leave> {
    if process.is_person(connection(cx)) {
        return Ok(Leave::default());
    }
    for (is_large, fills) in [(true, true), (true, false), (false, true), (false, false)] {
        let lets = Let { is_large, fills };
        if let Some(left) = leave(process, cx, command, (coming.mark(lets).as_bytes(), &[])) {
            let is_a_persons = left.is_a_persons();
            // the room to keep is the person's alone to give
            return Ok(Leave {
                lets: Let { is_large, fills: fills && is_a_persons },
                over: coming.over,
            });
        }
    }
    if command == PUTTING && coming.over.is_none() {
        // the gate asked nothing about it
        return Ok(Leave::default());
    }
    Err(changed())
}

pub(crate) fn changed() -> CallError<DataError> {
    CallError::Api(DataError::Path { why: PathError::Changed })
}

/// What lies at `path` now, for a caller of `cx` who takes its place only as it lay there when the call was let.
async fn seen(process: &impl DataHost, cx: &CallContext, session: &impl DataSession, path: &str) -> Reply<Option<Mark>> {
    let path = path.to_owned();
    looked_at(process, cx, session, move |store| Lying::at(store, &[&path]).mark).await
}

/// What `look` finds now in the project of `session`, for a caller of `cx` who takes a place only as it was when the call was
/// let; `None` for any other.
pub(crate) async fn looked_at<T: Send + 'static>(
    process: &impl DataHost,
    cx: &CallContext,
    session: &impl DataSession,
    look: impl FnOnce(&Store) -> T + Send + 'static,
) -> Reply<Option<T>> {
    if process.is_person(connection(cx)) || !is_held(process) {
        return Ok(None);
    }
    let store = Arc::clone(session.tapes().captures().store());
    Ok(Some(blocking(&**session.tasks(), TABLE_TASK, move || look(&store)).await?))
}

/// What lies at `path`, whose place the call at `command` of the caller of `cx` takes, where the call was let run on that.
///
/// # Errors
///
/// [PathError::Changed].
pub(crate) async fn held(
    process: &impl DataHost,
    cx: &CallContext,
    session: &impl DataSession,
    (command, path): (&str, &str),
) -> Reply<Option<Mark>> {
    let seen = seen(process, cx, session, path).await?;
    if seen.is_some() && leave_of(process, cx, command, (seen.as_ref(), &[])).is_none() {
        return Err(changed());
    }
    Ok(seen)
}

/// What let the call at `path` of the caller of `cx` run, on the state of this mark and with these files of instructions; taken
/// out. `None` where the gate let it run on another state, or not at all.
pub(crate) fn leave(process: &impl DataHost, cx: &CallContext, path: &str, (mark, files): (&[u8], &[String])) -> Option<Binding> {
    process.leaves().take_exact(&BindingKey::of(cx, Access::Call, path), mark, files)
}

/// [leave] for a mark that may be none, a person's.
pub(crate) fn leave_of(
    process: &impl DataHost,
    cx: &CallContext,
    path: &str,
    (mark, files): (Option<&Mark>, &[String]),
) -> Option<Binding> {
    leave(process, cx, path, (mark.map_or(&[], |mark| mark.as_bytes()), files))
}

/// The command that keeps export settings as the project's own: they lie at the path of one setting.
pub(crate) const KEEPING_EXPORTS: &str = "session.exports.set_project_settings";

/// The command that writes entries to disk.
pub const TAKING_OUT: &str = "data.take_out";

/// The command that removes entries.
pub(crate) const REMOVING: &str = "data.remove";
