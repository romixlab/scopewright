//! What follows an entry written into a project: an unsaved change, and its settings and scripts in use as they are now.

use crate::filled::store;
use crate::host::{DataHost, DataSession};
use std::sync::Arc;
use sw_api_types::{ActorId, EntryRef};
use sw_session_api::ChangeKind;

/// Counts `made` as an unsaved change of `session`, tells who follows the project, and has its settings and its scripts in use
/// as they are now.
pub(crate) async fn edited<H: DataHost>(process: &H, session: &Arc<H::Session>, made: EntryRef) {
    if let EntryRef::Project(entry) = made {
        session.change_tapes(|tapes| tapes.note_unsaved(entry));
    }
    session.tell(ChangeKind::Data);
    follow(process, session, made).await;
}

/// Has the settings and the scripts of `session` in use as they are after the entry `made`.
pub(crate) async fn follow<H: DataHost>(process: &H, session: &Arc<H::Session>, made: EntryRef) {
    crate::in_use::follow(process, &**session);
    let by = store(&**session).project().actor_of(made);
    sw_scripts::project_changed(process, session, by.unwrap_or(ActorId(0))).await;
}
