//! `capture.ask` (AI-36): eventfull's questions over the open project, the runs being written among them.
//!
//! A question reads files and decodes, so it runs on a thread of its own; it holds no lock of the session. A caller that
//! leaves stops its question.

use crate::process::Process;
use crate::state::Session;
use eventfull_query::{Budget, QueryError, Question, Source, questions};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use sw_actors::clipped;
use sw_capture_api::{ASK_WHY_MAX, AskErrorOwned, JsonTextOwned, READ_REPLY_MAX};
use sw_session_host::host::blocking;
use sw_track_reads::marks;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What the thread of a question is called.
const ASKING: &str = "question";

/// Most questions one session answers at once.
const ASKED_MAX: u8 = 4;

/// What the face puts around an answer, `{"Ok":..}`, in bytes.
const ENVELOPE_JSON_MAX: usize = 64;

/// Longest answer, in bytes.
const ANSWER_JSON_MAX: usize = READ_REPLY_MAX - ENVELOPE_JSON_MAX;

/// What a question answers.
type Reply = Result<JsonTextOwned, CallError<AskErrorOwned>>;

/// The questions a session answers now.
#[derive(Default)]
pub(crate) struct Questions(Arc<AtomicU8>);

/// One question being answered: dropped with its caller's wait, it stops the question.
struct Asked {
    stop: Arc<AtomicBool>,
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A place among the [ASKED_MAX], given back once the question's thread is done.
struct Place(Arc<AtomicU8>);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Questions {
    /// A place for one more question; none while [ASKED_MAX] are being answered.
    fn place(&self) -> Option<Place> {
        let more = |asked: u8| (asked < ASKED_MAX).then_some(asked + 1);
        let taken = self.0.try_update(Ordering::Relaxed, Ordering::Relaxed, more);
        taken.is_ok().then(|| Place(Arc::clone(&self.0)))
    }
}

/// Every question with its arguments.
pub(crate) fn listed() -> Reply {
    text(&json!({ "questions": questions() }).to_string())
}

/// The answer of `session`'s project to `question`, as its data is now.
pub(crate) async fn ask(process: &Process, session: &Session, question: &JsonTextOwned) -> Reply {
    let args: Map<String, Value> = serde_json::from_str(&question.json).map_err(|error| not_a_question(&error))?;
    let place = session.questions.place().ok_or(CallError::Api(AskErrorOwned::Busy))?;
    let source = source(process, session)?;
    let asked = Asked { stop: Arc::default() };
    let budget = Budget { cancel: Some(Arc::clone(&asked.stop)), ..Budget::default() };
    let answered = blocking(&*session.tasks, ASKING, move || {
        let _place = place;
        fitting(&source, &budget, args)
    })
    .await?;
    drop(asked);
    text(&answered?)
}

/// The project of `session` as eventfull asks it: read by the app's decoders, its times on the session's clock.
fn source(process: &Process, session: &Session) -> Result<Source, CallError<AskErrorOwned>> {
    let tapes = session.tapes();
    let captures = tapes.captures();
    let clock = captures.session();
    let named = clock.named().map_err(|error| Error::internal(format!("the session's clock: {error}")))?;
    let source = Source::of(Arc::clone(captures.store())).decoding(process.item_decoders());
    Ok(source.on_clock(named, captures.placement().maps(clock.key())))
}

/// The answer of `source` to the question `args`, at most [ANSWER_JSON_MAX] of it: of a list as many rows as fit, with
/// the cursor of the next one.
fn fitting(source: &Source, budget: &Budget, mut args: Map<String, Value>) -> Result<String, CallError<AskErrorOwned>> {
    loop {
        let question: Question = serde_json::from_value(Value::Object(args.clone())).map_err(|error| not_a_question(&error))?;
        let answer = source.ask_within(&question, budget).map_err(|error| refused(&error))?;
        let json = serde_json::to_string(&answer).map_err(|error| Error::internal(format!("the answer is no JSON: {error}")))?;
        if json.len() <= ANSWER_JSON_MAX {
            return Ok(json);
        }
        let rows = answer.list_end().map_or(0, |end| end.rows);
        if rows <= 1 {
            return Err(CallError::Api(AskErrorOwned::TooLong));
        }
        // rows differ in length, so a tenth less than fit on average
        let fit = rows.saturating_mul(ANSWER_JSON_MAX) / json.len() * 9 / 10;
        args.insert("limit".to_owned(), json!(fit.clamp(1, rows - 1)));
    }
}

/// `json` as an answer.
fn text(json: &str) -> Reply {
    let json = MaxLen::new(json.to_owned()).map_err(|_too_long| CallError::Api(AskErrorOwned::TooLong))?;
    Ok(JsonTextOwned { json })
}

fn why(text: &str) -> MaxLen<String, ASK_WHY_MAX> {
    MaxLen::new(clipped(text, ASK_WHY_MAX)).expect("clipped to ASK_WHY_MAX")
}

fn not_a_question(error: &serde_json::Error) -> CallError<AskErrorOwned> {
    CallError::Api(AskErrorOwned::NotAQuestion { why: why(&error.to_string()) })
}

/// Why eventfull gave no answer. A store that does not read is told no closer, as by the other reads: the log holds the
/// cause.
fn refused(error: &QueryError) -> CallError<AskErrorOwned> {
    match error {
        QueryError::Store(cause) | QueryError::Open { source: cause, .. } => {
            marks::not_read(cause);
            Error::internal("the project could not be read".to_owned()).into()
        }
        _ => CallError::Api(AskErrorOwned::NoAnswer { why: why(&error.to_string()) }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_free_again_once_its_question_is_done() {
        let questions = Questions::default();
        let mut places: Vec<_> = (0..ASKED_MAX).map(|_| questions.place().expect("free")).collect();
        assert!(questions.place().is_none(), "all are taken");
        places.pop();
        assert!(questions.place().is_some());
    }
}
