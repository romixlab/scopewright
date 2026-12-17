//! What the Sources tool shows, read through the command API, and the commands it sends: every one through the gate
//! on the app's own connection, as the person at the window.

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Arc;
use sw_api::sw_api_types::{SessionTime, SourceRefOwned};
use sw_api::sw_capture_api::{CaptureState, RECORD_SOURCES_MAX, RecordOntoOwned, RecordSpecOwned, TRACKS_PAGE_MAX, TrackFilterOwned};
use sw_api::sw_session_api::{ChangeKind, SourceInfoOwned};
use sw_panels::Api;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The session clock: what the tab counts a recording's length from.
pub type Now = Arc<dyn Fn() -> SessionTime + Send + Sync>;

// One page of tracks holds every track of a recording: it has a track per source.
const _: () = assert!(RECORD_SOURCES_MAX <= TRACKS_PAGE_MAX, "a recording's tracks fit one page");

/// The tracks read of a recording: all of them, as checked above.
const TRACKS_READ: u16 = {
    assert!(TRACKS_PAGE_MAX <= u16::MAX as usize, "a page's length fits the limit's type");
    TRACKS_PAGE_MAX as u16
};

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
    /// The session's sources, as `session.sources` lists them.
    pub(crate) sources: Vec<SourceInfoOwned>,
    /// Whether a tape records.
    pub(crate) state: CaptureState,
    /// The sources the running recording writes; empty while nothing records.
    pub(crate) recorded: BTreeSet<Key>,
}

/// Whether `what` changed something the tab shows.
pub(crate) fn shows(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Sources | ChangeKind::Capture)
}

/// A command of the capture area the tab sends.
#[derive(Debug, Clone)]
pub(crate) enum Command {
    /// Record these sources onto a new tape.
    Record(Vec<SourceRefOwned>),
    /// Stop the recording.
    Stop,
}

/// What a finished call gives the tab.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the sources and the capture state, or why it failed.
    Read(Result<Shown, String>),
    /// A command ended; `what` says it in words for the notice.
    Sent {
        /// The command in words: "Record 3 sources".
        what: String,
        /// Why it failed.
        result: Result<(), String>,
    },
}

/// Reads the sources, the capture state and, while a tape records, the sources it writes.
pub(crate) fn read(api: Api) -> impl Future<Output = Done> + Send + 'static {
    async move {
        let cx = CallContext::local();
        let shown = async {
            let sources = api.session().sources(&cx).await.map_err(|e| e.to_string())?.into_inner();
            let state = api.capture().state(&cx).await.map_err(|e| e.to_string())?;
            let recorded = match state {
                CaptureState::Recording { at, .. } => {
                    let filter = TrackFilterOwned { tape: Some(at.tape), source: None, name: None };
                    let page = api.capture().tracks(&cx, filter, None, TRACKS_READ).await.map_err(|e| e.to_string())?;
                    page.tracks.into_inner().iter().filter_map(|track| track.source.as_ref().map(Key::of)).collect()
                }
                CaptureState::Idle | CaptureState::Unknown(_) => BTreeSet::new(),
            };
            Ok(Shown { sources, state, recorded })
        };
        Done::Read(shown.await)
    }
}

/// Sends `command`, said in words as `what`.
pub(crate) fn send(api: Api, command: Command, what: String) -> impl Future<Output = Done> + Send + 'static {
    async move {
        let cx = CallContext::local();
        let area = api.capture();
        let result = match command {
            Command::Record(sources) => match MaxLen::new(sources) {
                Ok(sources) => {
                    let spec = RecordSpecOwned { sources: Some(sources), onto: RecordOntoOwned::Gathering };
                    area.record(&cx, spec).await.map(|_tape| ()).map_err(|e| e.to_string())
                }
                Err(error) => Err(format!("at most {RECORD_SOURCES_MAX} sources record at once: {error}")),
            },
            Command::Stop => area.stop(&cx).await.map(|_stopped| ()).map_err(|e| e.to_string()),
        };
        Done::Sent { what, result }
    }
}
