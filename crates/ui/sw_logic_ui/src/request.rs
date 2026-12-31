//! What the panel asks of the session: what the analyzer can do, a capture or a stream of it, and how far that is.

use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{JobId, JobInfoOwned, Jobs as _, Logic as _, Session as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{CaptureConfigOwned, Encoding, LaCapabilitiesOwned, StreamConfigOwned};
use ww_si::Hertz;

/// What an analyzer is asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// A number of samples around a trigger.
    Capture,
    /// Samples until it is stopped.
    Stream,
}

/// Why a job did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotStarted {
    /// This version of the app cannot do it.
    Unimplemented(String),
    /// The session or the device refused it.
    Refused(String),
}

/// What a finished request gave; each the error's text when it failed.
pub(crate) enum Done {
    /// The job as it now is; `None` when none is followed.
    Job(Option<(JobId, Result<JobInfoOwned, String>)>),
    /// The job started.
    Started(Way, Result<JobId, NotStarted>),
    /// The job was told to stop.
    Stopping(Result<(), String>),
    /// Why this version cannot stream; `None` when it can.
    Streams(Option<String>),
}

/// What `analyzer` can do.
pub(crate) async fn capabilities(api: Caller, analyzer: Result<SourceRefOwned, String>) -> Result<LaCapabilitiesOwned, String> {
    let session = api.session();
    let can = session.logic().capabilities(&api.cx(), analyzer?).await;
    can.map_err(|error| error.to_string())
}

/// How far `job` is.
pub(crate) async fn job(api: Caller, job: Option<JobId>) -> Done {
    let Some(job) = job else { return Done::Job(None) };
    let session = api.session();
    let info = session.jobs().one(&api.cx(), job).await;
    Done::Job(Some((job, info.map_err(|error| error.to_string()))))
}

/// Captures on `analyzer` as `config` says.
pub(crate) async fn capture(api: Caller, analyzer: SourceRefOwned, config: CaptureConfigOwned) -> Done {
    let session = api.session();
    let started = session.logic().capture(&api.cx(), analyzer, config).await;
    Done::Started(Way::Capture, started.map_err(not_started))
}

/// Records on `analyzer` as `config` says, until the job is cancelled.
pub(crate) async fn stream(api: Caller, analyzer: SourceRefOwned, config: StreamConfigOwned) -> Done {
    let session = api.session();
    let started = session.logic().stream(&api.cx(), analyzer, config).await;
    Done::Started(Way::Stream, started.map_err(not_started))
}

/// Whether this version streams: it is asked for a stream of no channel, which never starts one.
pub(crate) async fn streams(api: Caller, analyzer: SourceRefOwned) -> Done {
    let nothing = StreamConfigOwned {
        channels: MaxLen::default(),
        rate: Hertz::base(0_u32),
        encoding: Encoding::Raw,
        flush_interval: None,
        threshold: None,
    };
    let session = api.session();
    let asked = session.logic().stream(&api.cx(), analyzer, nothing).await;
    Done::Streams(match asked.map_err(not_started) {
        Err(NotStarted::Unimplemented(why)) => Some(why),
        Ok(_) | Err(NotStarted::Refused(_)) => None,
    })
}

/// Stops `job`.
pub(crate) async fn cancel(api: Caller, job: JobId) -> Done {
    let session = api.session();
    let stopped = session.jobs().cancel(&api.cx(), job).await;
    Done::Stopping(stopped.map_err(|error| error.to_string()))
}

fn not_started<E>(error: CallError<E>) -> NotStarted
where
    CallError<E>: ToString,
{
    let why = error.to_string();
    match error {
        CallError::Unimplemented(_) => NotStarted::Unimplemented(why),
        _ => NotStarted::Refused(why),
    }
}
