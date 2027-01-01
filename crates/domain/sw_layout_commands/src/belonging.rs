//! Which project a widget of the current layout is of: an agent or a script closes those of the project of its call alone.

use crate::{LayoutHost, places};
use sw_api_types::{RunId, SessionId, WidgetRefOwned, WidgetSourceOwned};
use sw_capture::eventfull_store::Store;
use sw_jobs::Host as _;
use sw_recording::RecordedSession as _;
use sw_session_host::lock::locked;
use sw_tiling::Who;

/// Whether `widget` shows a track of `store` or data of the project that session `id` holds.
pub(crate) fn shows_of<H: LayoutHost>(process: &H, (id, store): (SessionId, &Store), widget: &WidgetRefOwned) -> bool {
    let holds = |run: RunId| store.described(run).is_ok();
    match &widget.source {
        Some(WidgetSourceOwned::Track(track)) => holds(track.run),
        Some(WidgetSourceOwned::Pair(pair)) => holds(pair.x.run),
        Some(WidgetSourceOwned::Data(_)) => places::home_of(process, widget) == Some(id),
        _ => false,
    }
}

/// Whether `widget` is of other open projects alone than the one the call of `who` is for. What a window shows goes first, then
/// whose tracks or data the widget is on, then the project it was opened for. A person closes those of every project.
pub(crate) fn is_elsewhere<H: LayoutHost>(process: &H, who: &Who, widget: &WidgetRefOwned) -> bool {
    if !who.is_agent() {
        return false;
    }
    let is_other = |projects: &[SessionId]| !projects.contains(&who.session);
    let shown = sw_tiling::projects_showing(&locked(process.tiling()), widget);
    if !shown.is_empty() {
        return is_other(&shown);
    }
    let sessions = process.sessions();
    let holding = sessions.iter().filter(|session| {
        let store = session.tapes().captures().store().clone();
        shows_of(process, (session.id(), &store), widget)
    });
    let holding: Vec<SessionId> = holding.map(|session| session.id()).collect();
    if !holding.is_empty() {
        return is_other(&holding);
    }
    let home = places::opened_for(process, widget);
    home.is_some_and(|home| is_other(&[home]) && sessions.iter().any(|session| session.id() == home))
}
