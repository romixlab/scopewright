//! Which recordings hold some sources, and when each began: what a comparison of two recordings is counted from (FILE-35).

use super::held::PlacedRun;
use super::{Held, Opened, Reply, TrackHost, marks, time, unread};
use sw_api_types::{RunId, SessionTime, SourceRefOwned};
use sw_reader::ALL_TIME;

/// A recording that holds some of the sources asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRun {
    /// Which it is.
    pub run: RunId,
    /// The name of its file, else of its tape; empty where it has neither.
    pub name: String,
    /// When it began. That of a run on no tape is its first item of those sources.
    pub start: SessionTime,
    /// Which of the sources it has, as places in the list asked for.
    pub has: Vec<usize>,
}

/// The recordings that hold any of `sources` and pass `is_wanted`, by their start. One whose tracks do not read, or with no item
/// and no start, is left out.
///
/// # Errors
///
/// An internal error when the store does not read.
pub fn runs_of(session: &impl TrackHost, sources: &[SourceRefOwned], is_wanted: impl Fn(RunId) -> bool) -> Reply<Vec<SourceRun>> {
    let mut held = Held::of(session)?;
    let mut runs = Vec::new();
    for run in held.runs_from(None)?.into_iter().filter(|run| is_wanted(run.id)) {
        let (id, file, tape) = (run.id, run.file.clone(), run.tape);
        let placed = match held.place(session, run) {
            Ok(placed) => placed,
            Err(error) => {
                marks::not_read(&error);
                continue;
            }
        };
        let has = |source: &SourceRefOwned| placed.found.iter().any(|found| found.info.source.as_ref() == Some(source));
        let has: Vec<usize> = (sources.iter().enumerate()).filter(|(_, source)| has(source)).map(|(place, _)| place).collect();
        if has.is_empty() {
            continue;
        }
        let Some(start) = start_of(&held, &placed, sources)? else {
            continue;
        };
        let of_tape = || {
            let tapes = session.tapes();
            let tape = tapes.list().iter().find(|own| Some(own.id()) == tape)?;
            Some(tape.name().as_str().to_owned())
        };
        let name = file.or_else(of_tape).unwrap_or_default();
        runs.push(SourceRun { run: id, name, start, has });
    }
    runs.sort_by_key(|run| run.start.raw());
    Ok(runs)
}

/// When `run` began: as it was written, else at the first item of `sources`.
fn start_of(held: &Held, run: &PlacedRun, sources: &[SourceRefOwned]) -> Reply<Option<SessionTime>> {
    if let Some(written) = &run.written {
        return Ok(Some(time(written.start)));
    }
    let mut first = None;
    let is_asked = |source: &Option<SourceRefOwned>| source.as_ref().is_some_and(|source| sources.contains(source));
    for found in run.found.iter().filter(|found| is_asked(&found.info.source)) {
        let Some(source) = run.source(found) else { continue };
        let opened = Opened::open(found, (source, held.shift(found)?), None)?;
        let item = opened.reader.items(&ALL_TIME).map_err(|error| unread(&error))?.next();
        let start = item.transpose().map_err(|error| unread(&error))?.map(|item| item.start);
        first = match (first, start) {
            (Some(first), Some(start)) => Some(core::cmp::min(first, start)),
            (first, start) => first.or(start),
        };
    }
    Ok(first.map(time))
}
