//! What every source says of itself: its track's name, its clock, the facts of where it is from, the channels and the
//! span asked for.

use crate::{OpenError, Origin, lane};
use eventfull_export_host::api::{Clock, FactOwned, Ratio, ScalarOwned};
use eventfull_store::describe;
use eventfull_time::{Tick, TickSpan};
use sw_api_types::{RunId, TimeRange, TrackId, TrackRef};
use sw_capture::Captures;
use sw_project_reader::Run;
use sw_session_api::ExportRefused;
use ww_si::Nanos;
use ww_si::exact_units::Index;
use ww_si::units::Channel;
use ww_tape::TrackDefOwned;

/// Ticks a second of the session's clock.
const TICK_HZ: u64 = 1_000_000_000;

/// The session's clock: times are told from its zero, and as dates where that stands at one.
pub(crate) fn clock(captures: &Captures) -> Clock {
    let zero = captures.session().wall_zero().0;
    Clock {
        ticks_per_second: Ratio { num: TICK_HZ, den: 1 },
        start: 0,
        wall_zero: sw_items::tape::is_date(&Nanos::new(zero)).then_some(zero),
    }
}

/// The clock of one run of `origin`: times are told from its start, else from `first`, the first of it in the file, and as
/// dates where the run has one. The Python package tells the same start.
pub(crate) fn run_clock(captures: &Captures, run: Option<&Run>, first: i64) -> Result<Clock, OpenError> {
    let zero = captures.session().wall_zero().0;
    let (start, is_dated) = match run {
        Some(run) => (run.origin()?.0, run.started()?.is_some()),
        None => (first, true),
    };
    let is_date = |zero: &i64| is_dated && zero.checked_add(start).is_some_and(|at| sw_items::tape::is_date(&Nanos::new(at)));
    Ok(Clock { start, wall_zero: Some(zero).filter(is_date), ..clock(captures) })
}

/// The span asked for in ticks of the session's clock; `None` for all.
pub(crate) fn span(asked: Option<TimeRange>) -> Result<Option<TickSpan>, OpenError> {
    let Some(asked) = asked else { return Ok(None) };
    let span = TickSpan::new(Tick(asked.start.raw()), Tick(asked.end.raw()));
    span.map(Some).ok_or(OpenError::Spectrum(sw_sound::SoundError::Span))
}

/// The channels `asked` names of the `held` ones, each once and rising; all of them where it names none.
pub(crate) fn channels(asked: &[Index<Channel, u16>], held: usize) -> Result<Vec<usize>, OpenError> {
    if asked.is_empty() {
        return Ok((0..held).collect());
    }
    if let Some(channel) = asked.iter().find(|channel| usize::from(channel.get()) >= held) {
        return Err(OpenError::Refused(ExportRefused::NoChannel { channel: *channel }));
    }
    let mut chosen: Vec<usize> = asked.iter().map(|channel| usize::from(channel.get())).collect();
    chosen.sort_unstable();
    chosen.dedup();
    Ok(chosen)
}

/// The name on the lane of `track`, else what `def` calls it (TL-7).
pub(crate) fn name(captures: &Captures, track: TrackId, def: &TrackDefOwned) -> String {
    captures.lane_name(track).unwrap_or_else(|| def.label.clone())
}

/// The name of the lane of `track`, else what run `run` calls it, and whether it holds a sound.
pub(crate) fn named(captures: &Captures, run: RunId, track: TrackId) -> (String, bool) {
    let described = captures.store().described(run).ok();
    let def = described
        .as_ref()
        .and_then(|run| run.tracks.values().find(|def| describe::track_def_id(def) == track));
    def.map_or_else(
        || (format!("track {:#x}", track.0), false),
        |def| (name(captures, track, def), sw_sound::is_sound(def)),
    )
}

/// The fact `name`, without a unit.
pub(crate) fn fact(name: &str, value: ScalarOwned) -> FactOwned {
    FactOwned { name: name.to_owned(), value, unit: String::new() }
}

/// The fact `name` that is a text.
pub(crate) fn text(name: &str, value: &str) -> FactOwned {
    fact(name, ScalarOwned::Text(value.to_owned()))
}

/// Where an export of the tracks called `labels` is from, and the span asked for.
pub(crate) fn facts(labels: &[String], span: Option<TickSpan>, origin: &Origin) -> Vec<FactOwned> {
    let mut facts = vec![
        text("Project", &origin.project),
        text(if labels.len() == 1 { "Track" } else { "Tracks" }, &labels.join(", ")),
    ];
    facts.extend(origin.file.as_deref().map(|file| text("File", file)));
    if let Some(span) = span {
        facts.extend([
            fact("Span from", ScalarOwned::Time(span.start().0)),
            fact("Span to", ScalarOwned::Time(span.end().0)),
        ]);
    }
    facts.push(text("Scopewright", &origin.app));
    facts
}

/// The tracks alone: every run on their lanes is read.
pub(crate) fn ids(tracks: &[TrackRef]) -> Vec<TrackId> {
    tracks.iter().map(|track| track.track).collect()
}

/// Whether the lane of `track` is of a kind.
pub(crate) fn is(captures: &Captures, track: TrackId, kind: fn(&TrackDefOwned) -> bool) -> bool {
    lane::lane_def(captures, track).ok().flatten().is_some_and(|def| kind(&def))
}

/// The definitions of `tracks`, at least one and each of a kind.
pub(crate) fn defs(captures: &Captures, tracks: &[TrackRef], kind: fn(&TrackDefOwned) -> bool) -> Result<Vec<TrackDefOwned>, OpenError> {
    let wrong = || OpenError::Refused(ExportRefused::WrongTrack);
    let def = |track: &TrackRef| {
        let def = lane::lane_def(captures, track.track).map_err(OpenError::Lane)?;
        def.filter(kind).ok_or_else(wrong)
    };
    if tracks.is_empty() {
        Err(wrong())
    } else {
        tracks.iter().map(def).collect()
    }
}

/// The value of dimension `name` of `def`; none for a track without it.
pub(crate) fn dimension<'d>(def: &'d TrackDefOwned, name: &str) -> Option<&'d str> {
    def.dimensions
        .iter()
        .find(|dimension| dimension.name == name)
        .map(|dimension| dimension.value.as_str())
}
