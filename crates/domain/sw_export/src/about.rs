//! What every source says of itself: its track's name, its clock, the facts of where it is from, the channels and the
//! span asked for.

use crate::{OpenError, Origin};
use eventfull_export_base::{Fact, TimeBase, Value};
use eventfull_store::{Store, describe};
use eventfull_time::{Tick, TickSpan};
use exact_units::Ratio64;
use sw_api_types::{RunId, TimeRange, TrackId};
use sw_capture::Captures;
use sw_session_api::ExportRefused;
use ww_si::Nanos;
use ww_si::exact_units::Index;
use ww_si::units::Channel;

/// Ticks a second of the session's clock.
const TICK_HZ: u64 = 1_000_000_000;

/// The session's clock: times are told from its zero, and as dates where that stands at one.
pub(crate) fn clock(captures: &Captures) -> TimeBase {
    let zero = captures.session().wall_zero().0;
    let rate = Ratio64::int(TICK_HZ).expect("1 GHz is a rate");
    TimeBase {
        rate,
        start: Tick(0),
        wall_zero: sw_items::tape::is_date(&Nanos::new(zero)).then_some(zero),
    }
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

/// What run `run` calls `track`, and whether it holds a sound.
pub(crate) fn named(store: &Store, run: RunId, track: TrackId) -> (String, bool) {
    let described = store.described(run).ok();
    let def = described
        .as_ref()
        .and_then(|run| run.tracks.values().find(|def| describe::track_def_id(def) == track));
    def.map_or_else(|| (format!("track {:#x}", track.0), false), |def| (def.label.clone(), sw_sound::is_sound(def)))
}

/// Where an export of the tracks called `labels` is from, and the span asked for.
pub(crate) fn facts(labels: &[String], span: Option<TickSpan>, origin: &Origin) -> Vec<Fact> {
    let fact = |name: &str, value: Value| Fact { name: name.to_owned(), value, unit: String::new() };
    let text = |name: &str, value: &str| fact(name, Value::Text(value.to_owned()));
    let mut facts = vec![
        text("Project", &origin.project),
        text(if labels.len() == 1 { "Track" } else { "Tracks" }, &labels.join(", ")),
    ];
    facts.extend(origin.file.as_deref().map(|file| text("File", file)));
    if let Some(span) = span {
        facts.extend([
            fact("Span from", Value::Time(span.start())),
            fact("Span to", Value::Time(span.end())),
        ]);
    }
    facts.push(text("Scopewright", &origin.app));
    facts
}
