//! The signals a project keeps for a CAN bus, on the timeline by themselves as the bus begins to be recorded (CAN-6).
//!
//! The bus's own file ([BusFile]) names a DBC file of the project and the lanes to show. A bus begins to be recorded when
//! the run that records had no track of it before: a decoder the person detaches stays away until the next recording, also
//! when the bus or another source stops and joins the same run again. Nothing here sends on a bus or changes one.

use super::decoders::attach_in;
use super::{Reply, dbc};
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{DataPathOwned, SourceRefOwned, TrackRef};
use sw_attach::Decoded;
use sw_can::BusItem;
use sw_can::bench::{self, BusFile};
use sw_capture::Captures;
use sw_decode::Source;
use sw_recording::record::recorded;
use sw_session_api::{NOTICE_MAX, SessionError};
use sw_session_host::calls::cut;
use sw_session_host::host::blocking;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The name of the work that reads which sources a run has.
const TASK: &str = "sw-can-sources";

/// The most bytes of a bus's file, and what a longer one is refused with.
const BUS_FILE_MAX: dbc::LengthMax = (bench::FILE_MAX, "the file of a CAN bus has at most 256 KiB");

/// The sources the recording of a session had before a call of `capture.record`; none when nothing recorded.
pub(crate) struct HeldBefore(Vec<Source>);

impl HeldBefore {
    /// Those of `session` now: what it records, and what stopped earlier in the run that records.
    pub(crate) async fn of(session: &Arc<Session>) -> Self {
        let mut held: Vec<Source> = recorded(&**session).iter().map(source).collect();
        let running = {
            let tapes = session.tapes();
            tapes.recording().map(|(at, _)| (tapes.captures().clone(), at.run))
        };
        if let Some((captures, run)) = running {
            let read = move || sw_decode::sources_of(&captures, run);
            match blocking(&*Arc::clone(&session.tasks), TASK, read).await {
                Ok(Ok(sources)) => held.extend(sources),
                Ok(Err(error)) => not_attached(&error),
                Err(error) => not_attached(&error),
            }
        }
        Self(held)
    }

    /// Attaches the signals of each bus that `session` records and did not before, for the caller of `cx`. What is missing
    /// or broken is told once, in one notice; the frames record all the same.
    pub(crate) async fn attach_new(self, process: &Arc<Process>, cx: &CallContext, session: &Arc<Session>) {
        let mut failed = Vec::new();
        for frames in recorded(&**session) {
            if self.0.contains(&source(&frames)) {
                continue;
            }
            let Some(bus) = bus_of(frames.path.as_str()) else { continue };
            if let Err(why) = attach(process, cx, session, (&frames, bus)).await {
                failed.push(format!("{} {bus} is recorded without its signals: {why}", frames.role.0.as_str()));
            }
        }
        if !failed.is_empty() {
            tell(process, cx, &failed.join("; "));
        }
    }
}

/// The path of the bus whose received frames are the source at `path`: `can[0]` of `can[0].rx`. Another device's stream may
/// have such a name too, as `uart[0].rx` does; no file of a bus names it.
fn bus_of(path: &str) -> Option<&str> {
    let bus = path.strip_suffix(BusItem::Rx.name())?.strip_suffix('.')?;
    (!bus.is_empty()).then_some(bus)
}

/// Attaches the signals that the project of `session` keeps for `bus`, whose frames are the source `frames`; nothing when it
/// keeps none. Signals of the same file that are attached already become those that the project keeps.
///
/// # Errors
///
/// Why not, in words for the person.
async fn attach(
    process: &Arc<Process>,
    cx: &CallContext,
    session: &Arc<Session>,
    (frames, bus): (&SourceRefOwned, &str),
) -> Result<(), String> {
    let at = BusFile::path(frames.role.0.as_str(), bus);
    let Some(BusFile { dbc: Some(file), lanes, .. }) = kept(session, &at).await.map_err(|why| format!("{at}: {why}"))? else {
        return Ok(());
    };
    let path = DataPathOwned(MaxLen::new(file.clone()).map_err(|_long| format!("{at} names a path that is too long"))?);
    let made = dbc::made(session, &path, lanes).await.map_err(|error| format!("{file}: {}", why(&error)))?;
    let attached: Reply<_> = attach_in(process, cx, (Decoded::Made(made), None), (vec![frames.clone()], Vec::new())).await;
    attached.map(drop).map_err(|error| format!("{file}: {}", why(&error)))
}

/// What the file of a bus at `at` of the project of `session` keeps; `None` when there is no such file.
///
/// # Errors
///
/// Why it does not read, in words for the person.
async fn kept(session: &Arc<Session>, at: &str) -> Result<Option<BusFile>, String> {
    // a path no file can have names none
    let Ok(path) = MaxLen::new(at.to_owned()) else { return Ok(None) };
    let bytes = match dbc::read(session, &DataPathOwned(path), BUS_FILE_MAX).await {
        Ok(bytes) => bytes,
        Err(CallError::Api(SessionError::NotFound)) => return Ok(None),
        Err(error) => return Err(why(&error)),
    };
    let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
    BusFile::parse(&text).map(Some).map_err(|error| error.to_string())
}

/// The path of the DBC file that the project in `captures` keeps for the bus whose received frames are `frames`, of a device or of
/// an imported log; `None` for a track without a source, and for a bus without a DBC file.
///
/// # Errors
///
/// Why the file of the bus does not read, in words for the person.
pub(crate) fn dbc_of(captures: &Captures, frames: TrackRef) -> Result<Option<String>, String> {
    let source = sw_decode::source_of_track(captures, frames.run, frames.track).map_err(|error| error.to_string())?;
    let Some(source) = source else { return Ok(None) };
    let at = BusFile::path_of_recorded((source.role.as_str(), source.path.as_str()));
    let bytes = match dbc::bytes_of(captures.store(), &at, BUS_FILE_MAX) {
        Ok(bytes) => bytes,
        Err(CallError::Api(SessionError::NotFound)) => return Ok(None),
        Err(error) => return Err(format!("{at}: {}", why(&error))),
    };
    let text = String::from_utf8(bytes).map_err(|error| format!("{at}: {error}"))?;
    let file = BusFile::parse(&text).map_err(|error| format!("{at}: {error}"))?;
    Ok(file.dbc)
}

/// `error` in words for the person.
pub(crate) fn why(error: &CallError<SessionError>) -> String {
    match error {
        CallError::Api(SessionError::NotFound) => "the project has no such file".to_owned(),
        CallError::Api(SessionError::UnknownDecoder) => "it is no DBC file by its name".to_owned(),
        other => other.to_string(),
    }
}

/// Tells the person `text` as a notice of the caller of `cx`, and the app's log.
fn tell(process: &Arc<Process>, cx: &CallContext, text: &str) {
    not_attached(&text);
    let notice = MaxLen::new(cut(text, NOTICE_MAX).to_owned()).expect("cut to NOTICE_MAX");
    if let Err(error) = crate::notify::notify(process, cx, &notice) {
        // one a second from each caller: the log has it
        not_attached(&error);
    }
}

/// `of` as the tracks of a run name it.
fn source(of: &SourceRefOwned) -> Source {
    Source {
        role: of.role.0.as_str().to_owned(),
        path: of.path.as_str().to_owned(),
    }
}

/// The signals of a bus are not attached because of `why`.
fn not_attached(why: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "can.signals_not_attached",
        "the signals of a CAN bus are not attached: {why}",
        why: str = logweaver_marks::Text::format(format_args!("{why}")).as_str()
    );
}

#[cfg(test)]
mod tests {
    use super::bus_of;

    #[test]
    fn a_bus_is_told_by_the_stream_of_its_frames() {
        assert_eq!(bus_of("can[0].rx"), Some("can[0]"));
        assert_eq!(bus_of("slot[1].can[0].rx"), Some("slot[1].can[0]"));
        for other in ["can[0].bus_errors", "can[0].tx", "rx", ".rx", ""] {
            assert_eq!(bus_of(other), None, "{other}");
        }
    }
}
