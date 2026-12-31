//! `capture.ask` (AI-36): eventfull's questions over the open project, the runs being written among them, their answers in
//! the shape [sw_questions] gives them.
//!
//! A question reads files and decodes, so it runs on a thread of its own; it holds no lock of the session. A caller that
//! leaves stops its question.

use crate::process::Process;
use crate::state::Session;
use eventfull_query::{Budget, QueryError, Source};
use serde_json::{Map, Value};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_actors::clipped;
use sw_capture::eventfull_store::Store;
use sw_capture_api::{ASK_WHY_MAX, AskErrorOwned, JsonTextOwned, READ_REPLY_MAX};
use sw_questions::{Asking, Refusal, answer};
use sw_session_host::host::blocking;
use sw_track_reads::marks;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What the thread of a question is called.
const ASKING: &str = "question";

/// Most questions one session answers at once.
const ASKED_MAX: u8 = 4;

/// What a question answers.
type Reply = Result<JsonTextOwned, CallError<AskErrorOwned>>;

/// One question being answered: dropped with its caller's wait, it stops the question.
#[derive(Debug, Default)]
pub(crate) struct Asked {
    /// Set once nobody waits for the answer.
    pub(crate) stop: Arc<AtomicBool>,
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Every question in one line, and the arguments several of them take.
pub(crate) fn listed() -> Reply {
    text(&sw_questions::listed().to_string())
}

/// The answer of `session`'s project to `question`, as its data is now.
pub(crate) async fn ask(process: &Process, session: &Session, question: &JsonTextOwned) -> Reply {
    let args: Map<String, Value> = serde_json::from_str(&question.json).map_err(|error| refused(&Refusal::NotAQuestion(error)))?;
    let place = session.questions.place(ASKED_MAX).ok_or(CallError::Api(AskErrorOwned::Busy))?;
    let (source, store) = source(process, session)?;
    let asked = Asked::default();
    let budget = Budget { cancel: Some(Arc::clone(&asked.stop)), ..Budget::default() };
    let answered = blocking(&*session.tasks, ASKING, move || {
        let _place = place;
        let asking = Asking { source: &source, store: &store, budget: &budget };
        answer(&asking, args, READ_REPLY_MAX)
    })
    .await?;
    drop(asked);
    text(&answered.map_err(|error| refused(&error))?)
}

/// The project of `session` as eventfull asks it: read by the app's decoders, its times on the session's clock.
fn source(process: &Process, session: &Session) -> Result<(Source, Arc<Store>), CallError<AskErrorOwned>> {
    let tapes = session.tapes();
    let captures = tapes.captures();
    let clock = captures.session();
    let named = clock.named().map_err(|error| Error::internal(format!("the session's clock: {error}")))?;
    let store = Arc::clone(captures.store());
    let source = Source::of(Arc::clone(&store)).decoding(process.item_decoders());
    Ok((source.on_clock(named, captures.placement().maps(clock.key())), store))
}

/// `json` as an answer.
fn text(json: &str) -> Reply {
    let json = MaxLen::new(json.to_owned()).map_err(|_too_long| CallError::Api(AskErrorOwned::TooLong))?;
    Ok(JsonTextOwned { json })
}

fn why(text: &str) -> MaxLen<String, ASK_WHY_MAX> {
    MaxLen::new(clipped(text, ASK_WHY_MAX)).expect("clipped to ASK_WHY_MAX")
}

/// Why there is no answer. A store that does not read is told no closer, as by the other reads: the log holds the cause.
fn refused(refusal: &Refusal) -> CallError<AskErrorOwned> {
    match refusal {
        Refusal::Query(QueryError::Store(cause) | QueryError::Open { source: cause, .. }) => {
            marks::not_read(cause);
            Error::internal("the project could not be read".to_owned()).into()
        }
        Refusal::NotAQuestion(error) => CallError::Api(AskErrorOwned::NotAQuestion { why: why(&error.to_string()) }),
        Refusal::TooLong => CallError::Api(AskErrorOwned::TooLong),
        Refusal::Query(_) | Refusal::OverBytes { .. } => CallError::Api(AskErrorOwned::NoAnswer { why: why(&refusal.to_string()) }),
    }
}
