//! The end of the scripts of a project that closes, and of all at a quit (SCR-1): each is stopped as `scripts.stop` does,
//! and has its `on_end` and its values put back on the session it belongs to before that goes. What stays on all the same
//! is told.

use super::{ScriptHost, ScriptedSession, Scripting, marks};
use core::task::{Context, Poll, Waker};
use std::sync::Arc;
use sw_api_types::{ActorId, SessionId};
use sw_script::{AtEnd, Closing, Value};
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_settings::ScriptEnd;
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, Error};

/// Most entries of what projects that closed left on, until the app tells them.
const STAYS_ON_MAX: usize = 64;

/// What a run does at its end by the setting `end`.
pub(super) fn at_end(end: ScriptEnd) -> AtEnd {
    match end {
        ScriptEnd::ListLeftOn => AtEnd::ListLeftOn,
        ScriptEnd::PutBack => AtEnd::PutBack,
        ScriptEnd::Nothing => AtEnd::Nothing,
    }
}

/// Something a script of a project that closes left on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaysOn {
    /// The name of the project.
    pub project: String,
    /// What is on: a command or a property, by its path.
    pub path: String,
}

/// The end of the scripts of every open project, begun by [end_all]; none starts until it drops.
pub struct ScriptsEnd {
    ends: BoxFuture<'static, bool>,
    is_over: bool,
    _closing: Vec<Closing>,
}

impl ScriptsEnd {
    /// Whether each script ended, or took longer than it may. A window asks once per frame until it says so.
    pub fn is_over(&mut self) -> bool {
        if self.is_over {
            return true;
        }
        let mut cx = Context::from_waker(Waker::noop());
        if let Poll::Ready(is_done) = self.ends.as_mut().poll(&mut cx) {
            self.is_over = true;
            if !is_done {
                marks::scripts_late();
            }
        }
        self.is_over
    }
}

/// The names of the scripts that run in `session`, of every open project for `None`, the oldest first.
pub fn running(host: &impl ScriptHost, session: Option<SessionId>) -> Vec<String> {
    let scripts = host.scripting();
    let runs = scripts.runs.running(session);
    runs.iter()
        .filter_map(|run| {
            let kept = scripts.script(run.session, run.script);
            // the actor of one that was removed while it runs still has a name, with a number after it
            kept.map(|kept| kept.info.name.to_string()).or_else(|| host.actors().name_of(run.actor))
        })
        .collect()
}

/// Stops every script, before a quit.
pub fn end_all<H: ScriptHost>(host: &Arc<H>) -> ScriptsEnd {
    let sessions = host.sessions();
    let closing = sessions.iter().map(|session| host.scripting().runs.closing(session.id())).collect();
    let host = host.clone();
    let ends = Box::pin(async move { host.scripting().runs.end(|_| true).await });
    ScriptsEnd { ends, is_over: false, _closing: closing }
}

/// What the scripts of the open projects left on.
pub fn left_on(host: &impl ScriptHost) -> Vec<StaysOn> {
    let sessions = host.sessions();
    sessions.iter().flat_map(|session| stays_on(host.scripting(), &**session)).collect()
}

/// What scripts of projects that closed left on, since the last call.
pub fn take_left_on(host: &impl ScriptHost) -> Vec<StaysOn> {
    core::mem::take(&mut *locked(&host.scripting().stays_on))
}

/// What the runs of `session` left on.
fn stays_on(scripts: &Scripting, session: &impl ScriptedSession) -> Vec<StaysOn> {
    let left = scripts.runs.left_on(Some(session.id()));
    if left.is_empty() {
        return Vec::new();
    }
    let project = session.info().name.to_string();
    left.into_iter()
        .map(|(_, left)| StaysOn { project: project.clone(), path: left.path.to_string() })
        .collect()
}

/// Stops the scripts of `session`, which closes, and waits for their ends. None starts there until the answer drops.
///
/// # Errors
///
/// The caller is one of them: it would wait for itself.
pub async fn end_of<H: ScriptHost>(host: &H, cx: &CallContext, session: &H::Session) -> Result<Closing, Error> {
    let runs = &host.scripting().runs;
    let me = host.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    if runs.running(Some(session.id())).iter().any(|run| run.actor == me.id) {
        return Err(Error::denied("a script cannot close the project it runs in"));
    }
    let closing = runs.closing(session.id());
    if !runs.end(|of| of.session == session.id()).await {
        marks::scripts_late();
    }
    Ok(closing)
}

/// Forgets the runs of `session`, whose project closed under the name `project`, and keeps what they left on to be told.
pub fn closed<H: ScriptHost>(host: &H, session: &H::Session, left: Vec<StaysOn>) {
    host.scripting().runs.forget(session.id());
    host.scripting().drafts.forget(session.id());
    let mut told = locked(&host.scripting().stays_on);
    for entry in left {
        marks::stays_on(&entry.path);
        if told.len() < STAYS_ON_MAX {
            told.push(entry);
        }
    }
}

/// What the runs of `session` left on, read before its project closes: its name goes with it.
pub fn left_by<H: ScriptHost>(host: &H, session: &H::Session) -> Vec<StaysOn> {
    stays_on(host.scripting(), session)
}

/// Stops the scripts of every project before `process` ends, waits for their ends, and logs what stays on. The answer
/// lets none start until it drops.
#[cfg(not(target_arch = "wasm32"))]
pub fn at_quit<H: ScriptHost>(host: &H) -> Vec<Closing> {
    let sessions = host.sessions();
    let closing = sessions.iter().map(|session| host.scripting().runs.closing(session.id())).collect();
    if !futures_lite::future::block_on(host.scripting().runs.end(|_| true)) {
        marks::scripts_late();
    }
    for session in sessions.iter().filter(|session| !session.has_left()) {
        for entry in stays_on(host.scripting(), &**session) {
            marks::stays_on(&entry.path);
        }
    }
    closing
}

/// A device was given a call at `path` by `by`, or `written` there: what a script left on may be off now.
pub fn acted<H: ScriptHost>(host: &H, by: ActorId, path: &str, written: Option<&Value>) {
    let runs = &host.scripting().runs;
    let is_changed = match written {
        Some(value) => runs.written(by, path, value),
        None => runs.called(by, path),
    };
    if is_changed {
        for session in host.sessions() {
            session.note(ChangeKind::Scripts);
        }
    }
}
