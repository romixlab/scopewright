//! What the links need of the app that serves them.

use super::Links;
use std::sync::{Arc, MutexGuard};
use sw_api_types::{ProjectId, RoleOwned, SessionId};
use sw_areas::Areas;
use sw_session::View;
use sw_session_api::ChangeKind;
use sw_session_host::Tasks;
use sw_track_reads::TrackHost;
use sw_view_api::ViewError;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// A session a link leads into.
pub trait LinkedSession: TrackHost + 'static {
    /// Its number.
    fn id(&self) -> SessionId;

    /// How many times its tapes moved to another store.
    fn stores(&self) -> u64;

    /// The shared view of it, held for as long as the guard lives.
    fn view(&self) -> MutexGuard<'_, View>;

    /// Runs `change` on the view, and notes it when the view is another one then.
    fn change_view<T>(&self, change: impl FnOnce(&mut View) -> T) -> T;

    /// Notes that `what` changed, for the callers that follow the session's changes.
    fn note(&self, what: ChangeKind);

    /// Gives the presence in the view to every caller that follows it.
    fn publish_presence(&self);
}

/// What the links need of the app that serves them.
pub trait LinkHost: Send + Sync + 'static {
    /// The app's sessions.
    type Session: LinkedSession;

    /// The links given out, held for as long as the guard lives.
    fn links(&self) -> MutexGuard<'_, Links>;

    /// What the person drew around, held for as long as the guard lives.
    fn areas(&self) -> MutexGuard<'_, Areas>;

    /// Where a look at a target runs that may read files.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// Session `id`; `None` once it closed.
    fn session(&self, id: SessionId) -> Option<Arc<Self::Session>>;

    /// The session the caller of `cx` acts on.
    ///
    /// # Errors
    ///
    /// When the caller has none.
    fn session_of(&self, cx: &CallContext) -> Result<Arc<Self::Session>, Error>;

    /// The open session whose project is `project`.
    fn holder(&self, project: ProjectId) -> Option<Arc<Self::Session>>;

    /// Whether a device is or was connected as `role`.
    fn knows_role(&self, role: &str) -> bool;

    /// Asks the app to bring the timeline of `session` to the front.
    fn reveal_timeline(&self, session: SessionId);

    /// Opens the view of the device connected as `role`, or asks the app to bring the open one to the front.
    ///
    /// # Errors
    ///
    /// When the app has no such view or no room for it.
    fn open_device(&self, cx: &CallContext, role: RoleOwned) -> Result<(), CallError<ViewError>>;
}
