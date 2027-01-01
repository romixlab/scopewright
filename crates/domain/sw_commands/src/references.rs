//! Where the projects must lie that a project opened for a caller refers to (AI-9).

use std::path::PathBuf;
use sw_paths::Folders;
use sw_session_api::SessionError;
use wire_weaver::call::{CallError, Error};

/// What a project command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The places the projects that a project opened for the caller of `cx` refers to must lie in: the projects folder for an
/// agent or a tool that does not read anywhere, those of [crate::far_reads] for an agent on another PC that would ask, none
/// for anyone else.
pub(crate) fn references_in(
    process: &crate::process::Process,
    folders: &Folders,
    cx: &wire_weaver::CallContext,
) -> Reply<Option<Vec<PathBuf>>> {
    let actors = &process.actors;
    let me_on = sw_session_host::calls::connection(cx);
    let me = actors.me(me_on).map_err(|e| Error::denied(e.to_string()))?;
    let confined = me.kind != sw_api_types::ActorKind::Person && !actors.reach().read_anywhere;
    if confined {
        return Ok(Some(vec![folders.projects()]));
    }
    Ok(crate::far_reads::references_in(process, folders, cx))
}
