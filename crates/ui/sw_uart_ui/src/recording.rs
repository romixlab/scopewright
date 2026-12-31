//! The recording of a terminal's port: the same commands as the Record panel's (REC-21), for this one input. The
//! terminal goes on beside it (DEV-37).

use egui::Context;
use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_capture_api::{CaptureError, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// How long after a read that failed it is read again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// An answer of the session.
enum Done {
    /// Whether the port is recorded.
    Read(bool),
    /// A start or a stop, or why not.
    Sent(Result<(), String>),
}

/// Whether the port is recorded, and the switch of it.
pub(crate) struct Recording {
    api: Api,
    /// The port's bytes as the session names them; or why they have no name.
    source: Result<SourceRefOwned, String>,
    feed: Feed<Done, Failed, Changes>,
    is_on: bool,
    trouble: Option<String>,
}

impl Recording {
    /// Follows the recording of the port `port` of the device of `role`.
    pub(crate) fn new(api: Api, role: &str, port: &str) -> Self {
        let feed = sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Capture | ChangeKind::Sources));
        Self {
            api,
            source: sw_panels::bus_source(role, &format!("{port}.rx")),
            feed,
            is_on: false,
            trouble: None,
        }
    }

    /// Takes in what the session said since the last call.
    pub(crate) fn poll(&mut self, ctx: &Context) {
        let Ok(source) = &self.source else { return };
        let api = &self.api;
        let done = self.feed.poll(ctx, || {
            let source = source.clone();
            sw_panels::run(api, Spec::read("uart.recorded"), move |api| is_recorded(api, source.clone()))
        });
        for done in done {
            match done {
                Ok(Done::Read(is_on)) => self.is_on = is_on,
                Ok(Done::Sent(sent)) => self.trouble = sent.err(),
                Err(failure) => self.trouble = Some(failure.to_string()),
            }
        }
        // the switch says what was read last; a session that cannot tell records nothing
        let _failed = sw_panels::failed_read(&mut self.feed, ctx, RETRY);
    }

    /// Whether the port is recorded now.
    pub(crate) fn is_on(&self) -> bool {
        self.is_on
    }

    /// Why the last start or stop failed.
    pub(crate) fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    /// Why it cannot be switched now.
    pub(crate) fn off(&self) -> Option<String> {
        match &self.source {
            Err(why) => Some(why.clone()),
            Ok(_) if self.feed.commands_waiting() > 0 => Some("The last start or stop waits for its answer".to_owned()),
            Ok(_) => None,
        }
    }

    /// Starts recording the port, or stops it.
    pub(crate) fn switch(&mut self) {
        let Ok(source) = self.source.clone() else { return };
        let (api, is_on) = (&self.api, self.is_on);
        self.trouble = None;
        let sent = self.feed.send(|| {
            sw_panels::spawn(api, "uart.record", |api| async move {
                let done = if is_on {
                    stop(&api, source).await
                } else {
                    start(&api, source).await
                };
                Ok(Done::Sent(done))
            })
        });
        if let Err(full) = sent {
            self.trouble = Some(full.to_string());
        }
    }
}

async fn is_recorded(api: Caller, source: SourceRefOwned) -> Result<Done, Failed> {
    let recorded = match api.capture().recorded(&api.cx()).await {
        Ok(recorded) => recorded.into_inner(),
        Err(CallError::Api(CaptureError::NotRecording)) => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    Ok(Done::Read(recorded.contains(&source)))
}

async fn start(api: &Caller, source: SourceRefOwned) -> Result<(), String> {
    let sources = MaxLen::new(vec![source]).map_err(|error| error.to_string())?;
    let spec = RecordSpecOwned { sources: Some(sources), onto: RecordOntoOwned::Gathering };
    let started = api.capture().record(&api.cx(), spec).await.map_err(|error| format!("Not recorded: {error}"))?;
    let refused = started.refused.into_inner();
    refused.first().map_or(Ok(()), |one| Err(format!("Not recorded: {}", one.why)))
}

async fn stop(api: &Caller, source: SourceRefOwned) -> Result<(), String> {
    let sources = MaxLen::new(vec![source]).map_err(|error| error.to_string())?;
    let stopped = api.capture().stop(&api.cx(), Some(sources)).await;
    stopped.map(drop).map_err(|error| format!("The recording did not stop: {error}"))
}
