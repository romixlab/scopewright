//! What the Sources tool shows, read through the command API, and the commands it sends: every one through the gate
//! on the window's connection, as the person at it.

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::{SessionTime, SourceRefOwned};
use sw_api::sw_capture_api::{CaptureState, RECORD_SOURCES_MAX, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_session_api::{ChangeKind, MissingSourcesOwned, SourceInfoOwned, TakeLayoutOwned};
use sw_panels::Failed;
use ww_api::prelude::MaxLen;

/// The session clock: what the tab counts a recording's length from.
pub type Now = Arc<dyn Fn() -> SessionTime + Send + Sync>;

/// A source as the tab keeps it: its role and its path on the device.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Key {
    pub(crate) role: String,
    pub(crate) path: String,
}

impl Key {
    pub(crate) fn of(source: &SourceRefOwned) -> Self {
        Self {
            role: source.role.0.as_str().to_owned(),
            path: source.path.as_str().to_owned(),
        }
    }
}

/// One read of the sources and the capture state.
#[derive(Debug, Clone)]
pub(crate) struct Shown {
    /// The session's sources, as `session.sources.list` lists them.
    pub(crate) sources: Vec<SourceInfoOwned>,
    /// The devices, and the parts of them, without sources, as `session.sources.missing` tells them.
    pub(crate) missing: Vec<MissingSourcesOwned>,
    /// Whether a tape records.
    pub(crate) state: CaptureState,
    /// The sources the session records now; empty while nothing records.
    pub(crate) recorded: BTreeSet<Key>,
}

/// Whether `what` changed something the tab shows.
pub(crate) fn shows(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Sources | ChangeKind::Capture)
}

/// A command the tab sends.
#[derive(Debug, Clone)]
pub(crate) enum Command {
    /// Record these sources: onto a new run, or joining the one that records.
    Record(Vec<SourceRefOwned>),
    /// Stop recording these sources, or every source with `None`.
    Stop(Option<Vec<SourceRefOwned>>),
    /// Lay out the next recordings of this source, a sound card's input.
    LayOut(SourceRefOwned, TakeLayoutOwned),
}

/// What a finished call gives the tab.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the sources and the capture state.
    Read(Shown),
    /// A command ended; `what` says it in words for the notice.
    Sent {
        /// The command in words: "Record 3 sources".
        what: String,
        /// Why it failed.
        result: Result<(), String>,
    },
}

/// Reads the sources, the capture state and the sources the session records.
// spirit-level: allow(near-duplicate-fns) the Record panel replaces this one, which goes with REC-21
pub(crate) fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let sources = api.session().sources().list(&cx).await?.into_inner();
        let missing = api.session().sources().missing(&cx).await?.into_inner();
        let state = api.capture().state(&cx).await?;
        let recorded = api.capture().recorded(&cx).await?.into_inner().iter().map(Key::of).collect();
        Ok(Done::Read(Shown { sources, missing, state, recorded }))
    }
}

/// Sends `command`, said in words as `what`.
pub(crate) fn send(api: Caller, command: Command, what: String) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let area = api.capture();
        let result = match command {
            Command::Record(sources) => match MaxLen::new(sources) {
                Ok(sources) => {
                    let spec = RecordSpecOwned { sources: Some(sources), onto: RecordOntoOwned::Gathering };
                    area.record(&cx, spec).await.map(|_tape| ()).map_err(|e| e.to_string())
                }
                Err(error) => Err(too_many(&error)),
            },
            Command::Stop(sources) => match sources.map(MaxLen::new).transpose() {
                Ok(sources) => area.stop(&cx, sources).await.map(|_stopped| ()).map_err(|e| e.to_string()),
                Err(error) => Err(too_many(&error)),
            },
            Command::LayOut(source, layout) => {
                let session = api.session();
                session.sources().lay_out(&cx, source, layout).await.map_err(|e| e.to_string())
            }
        };
        Ok(Done::Sent { what, result })
    }
}

/// More sources than one command names.
fn too_many(error: &impl core::fmt::Display) -> String {
    format!("at most {RECORD_SOURCES_MAX} sources record at once: {error}")
}
