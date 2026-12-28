//! A question asked, and its answer in its shape.

use crate::paged::Paged;
use crate::room::Room;
use crate::{Refusal, items, listing, paged, shapes, tones};
use eventfull_core::{RunId, TrackId};
use eventfull_query::{Answer, Budget, Question, Source, TrackName};
use eventfull_store::{Store, layout};
use exact_units::Ratio64;
use serde_json::{Map, Value, json};
use ww_tape::TrackKindOwned;

/// Most columns a caller picks.
const FIELDS_MAX: usize = 64;

/// The project asked.
pub struct Asking<'a> {
    /// The project as eventfull asks it.
    pub source: &'a Source,
    /// The same, for what its answers leave out: the exact step of a series.
    pub store: &'a Store,
    /// How much one question may read.
    pub budget: &'a Budget,
}

impl Asking<'_> {
    /// eventfull's answer to `args`.
    pub(crate) fn ask(&self, args: &Map<String, Value>) -> Result<Answer, Refusal> {
        let question: Question = serde_json::from_value(Value::Object(args.clone()))?;
        Ok(self.source.ask_within(&question, self.budget)?)
    }

    /// The ticks from a sample of `track` in the run typed as `run` to the next; none for a track of no samples. A
    /// project places every run on its clock by an offset alone, so they are the ticks of an answer's times too.
    pub(crate) fn step(&self, track: &TrackName, run: &str) -> Option<Ratio64> {
        let id = TrackId(u64::from_str_radix(&track.id, 16).ok()?);
        let state = self.store.project().state();
        let run: RunId = *state.runs.keys().find(|id| layout::run_name(id).starts_with(run))?;
        let described = self.store.described(run).ok()?;
        match &described.track_by_id(id)?.kind {
            TrackKindOwned::Series(series) if series.axes.is_empty() => Some(series.period),
            _ => None,
        }
    }
}

/// How a question whose rows are all read at once is answered: to its arguments, with the columns picked.
type Read = fn(&Asking<'_>, Map<String, Value>, Option<&[String]>) -> Result<Paged, Refusal>;

/// The answer to the question `args`, a JSON object of at most `reply_len_max` bytes with what a face puts around it. Of
/// rows as many as fit, with the cursor of the next one.
///
/// # Errors
///
/// [Refusal]: `args` are no question, the project has no answer, or it is too long and has no rows to leave out.
pub fn answer(asking: &Asking<'_>, mut args: Map<String, Value>, reply_len_max: usize) -> Result<String, Refusal> {
    let room = Room::of(&mut args, reply_len_max)?;
    let fields = fields(&mut args)?;
    let fields = fields.as_deref();
    let name = args.get("question").and_then(Value::as_str).unwrap_or_default().to_owned();
    if let Some(read) = read_at_once(&name) {
        let first = paged::cursor(&mut args)?;
        return read(asking, args, fields)?.fitting(first, &room);
    }
    match name.as_str() {
        "questions" => questions(&args, &room),
        "items" | "search" => list(asking, args, fields, &room),
        _ if fields.is_some() => {
            let why = "it picks the columns of buckets, spectrum, tones, items and search";
            Err(Refusal::argument("fields", why))
        }
        _ => list(asking, args, None, &room),
    }
}

/// How the question `name` is answered when its rows are all read at once; none for any other.
fn read_at_once(name: &str) -> Option<Read> {
    match name {
        "buckets" => Some(shapes::buckets),
        "spectrum" => Some(shapes::spectrum),
        "tones" => Some(tones::answer),
        _ => None,
    }
}

/// The answer to `questions`, which has no rows to leave out.
fn questions(args: &Map<String, Value>, room: &Room) -> Result<String, Refusal> {
    let told = listing::one(args)?;
    room.takes(told).map_err(|over| over.fewer(0).err().unwrap_or(Refusal::TooLong))
}

/// The answer to a question whose rows eventfull gives a page at a time: asked again for fewer where they do not fit.
fn list(asking: &Asking<'_>, mut args: Map<String, Value>, fields: Option<&[String]>, room: &Room) -> Result<String, Refusal> {
    loop {
        let answer = asking.ask(&args)?;
        let rows = answer.list_end().map_or(0, |end| end.rows);
        match room.takes(items::shaped(asking, &answer, fields)?) {
            Ok(text) => return Ok(text),
            Err(over) => drop(args.insert("limit".to_owned(), json!(over.fewer(rows)?))),
        }
    }
}

/// The columns `args` pick, taken out of them.
fn fields(args: &mut Map<String, Value>) -> Result<Option<Vec<String>>, Refusal> {
    let wrong = || Refusal::argument("fields", format!("a list of 1 to {FIELDS_MAX} names"));
    let names = match args.remove("fields") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(names)) if (1..=FIELDS_MAX).contains(&names.len()) => names,
        Some(_) => return Err(wrong()),
    };
    let names = names.iter().map(|name| name.as_str().map(str::to_owned));
    names.collect::<Option<Vec<String>>>().map(Some).ok_or_else(wrong)
}
