//! The tables that callers fill, and what every command on data shares: its answer, its thread, and how a change is noted.

use crate::host::{DataHost, DataSession};
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorId, ActorKind, EntryRef};
use sw_capture::Actor;
use sw_capture::eventfull_store::Store;
use sw_data::tables::Tables;
use sw_data_api::DataError;
use sw_session::{Doer, Editor};
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use wire_weaver::call::CallError;

/// The name of the work on tables, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub(crate) const TABLE_TASK: &str = "sw-data-table";

/// What a command on data answers.
pub type Reply<T> = Result<T, CallError<DataError>>;

/// The tables that callers fill in the project of a session.
#[derive(Default)]
pub struct Filled(Mutex<Option<Arc<Tables>>>);

impl Filled {
    /// Those of the store that `session` has now. Those of a store it had before end early.
    pub(crate) fn of(&self, session: &impl DataSession) -> Arc<Tables> {
        let (store, clock) = {
            let tapes = session.tapes();
            let captures = tapes.captures();
            (Arc::clone(captures.store()), captures.session().key())
        };
        let mut held = locked(&self.0);
        match held.as_ref().filter(|tables| tables.is_of(&store)) {
            Some(tables) => Arc::clone(tables),
            None => Arc::clone(held.insert(Arc::new(Tables::new(&store, clock)))),
        }
    }

    /// Ends early what connections fill that are not `connected` any more.
    pub(crate) fn keep(&self, session: &impl DataSession, connected: impl Fn(u64) -> bool) {
        let Some(tables) = locked(&self.0).clone() else { return };
        let gone = tables.take_gone(connected);
        if gone.is_empty() {
            return;
        }
        // each closes its run as it is dropped, which writes to the disk; without a thread it is closed here
        if session.tasks().blocking(TABLE_TASK, Box::new(move || drop(gone))).is_ok() {
            session.tell(ChangeKind::Data);
        }
    }
}

/// Whether a connection, by its number, is still there.
pub(crate) fn connected<H: DataHost>(process: &H) -> impl Fn(u64) -> bool + use<H> {
    let connected = process.actors().connections();
    move |connection| connected.iter().any(|c| u64::from(c.0) == connection)
}

/// Ends early every table that is filled in the project of `session`, which is copied to another file: a copy holds no
/// table that somebody writes. Their rows stay.
#[cfg(not(target_arch = "wasm32"))]
pub fn end_all(session: &impl DataSession) {
    let tables = locked(&session.filled().0).clone();
    drop(tables.map(|tables| tables.take_gone(|_connection| false)));
}

/// `actor`, which is a `kind`, as the project of `session` names who writes.
pub(crate) fn writes_as(session: &impl DataSession, actor: ActorId, kind: ActorKind) -> Actor {
    let name = session.kept_name(actor);
    let editor = Editor {
        actor,
        doer: Doer { name: &name, kind },
        now: session.clock().now(),
    };
    session.change_tapes(|tapes| tapes.writes_as(editor))
}

/// Counts what lies at `path` as an unsaved change, and tells who follows the project.
pub(crate) fn changed(session: &impl DataSession, path: &str) {
    session.change_tapes(|tapes| {
        let made = tapes.captures().store().path_versions(path).pop();
        if let Some(EntryRef::Project(entry)) = made.map(|version| version.by.at) {
            tapes.note_unsaved(entry);
        }
    });
    session.tell(ChangeKind::Data);
}

pub(crate) fn store(session: &impl DataSession) -> Arc<Store> {
    Arc::clone(session.tapes().captures().store())
}
