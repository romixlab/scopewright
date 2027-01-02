//! What every save does first, to a file or to a page's download: the window's layout, the tapes and the recipes of the
//! analyses go into the session's store (PLAT-8).

use crate::project;
use crate::state::Session;
use sw_api_types::SessionTime;
use sw_capture::Captures;
use sw_jobs::recipes::Recipes;
use sw_layouts::Layout;
use sw_session::Tapes;
use sw_session_api::SessionError;
use wire_weaver::call::CallError;

/// Gives the project of `session` `layout`, the arrangement of the window that shows it, to keep with the save. A
/// layout the project cannot keep leaves the one it had: the save goes on.
pub(crate) fn keep_layout(session: &Session, layout: Option<&Layout>) {
    let Some(layout) = layout else { return };
    if let Err(error) = session.tapes().set_project_layout(layout) {
        let why = error.to_string();
        logweaver_marks::warn!(name: "save.layout_unkept", "the project's layout is not kept: {why}", why: str = &why);
    }
}

/// Stores `tapes` and the `recipes` of the session's derived tracks, seals what the runs hold, and gives their store to
/// seal. Without a recording their runs close at `now`, so the next act opens a new bench run; a recording goes on.
pub(crate) fn stored(tapes: &mut Tapes, now: SessionTime, recipes: &Recipes) -> Result<Captures, CallError<SessionError>> {
    if tapes.recording().is_none() {
        // a script goes on filling its tracks over a save (SCR-1)
        tapes.close_unfilled_runs(now).map_err(project::tape_error)?;
    }
    tapes.store().map_err(project::tape_error)?;
    recipes.store(tapes.captures()).map_err(project::tape_error)?;
    tapes.seal_runs().map_err(project::tape_error)?;
    Ok(tapes.captures().clone())
}
