//! `session.analyses.start` of a filter track: the events of an events track whose field passes a filter, as a track of
//! their own, written as a job (TL-263).
//!
//! The job is one of the analyses (module `analysis`): a result per run of an events track, a part of its lane, its run
//! shown over its events track once an event passes, growing as the input is read. Its events are the input's as they
//! are, so its lane draws them as the input's lane does. A field of a quantity type reads by the definition in the
//! file; an older file leaves it out: [Host::snapshots] finds it then.

use crate::analysis::{self, Entry, Kind};
use crate::follow::FollowKind;
use crate::offer::Offer;
use crate::work::{Host, Reply};
use eventfull_filter::{FilterOwned, Producer};
use std::sync::Arc;
use sw_analyses_api::{FILTERS_MAX, FieldFilterOwned, FilterInfoOwned, FilterSettingsOwned, ResultLane};
use sw_api_types::{ActorId, RunId, TimeRange, TrackRef};
use sw_capture::TickSpan;
use sw_producers::filter::{Filter, FilterSettings};
use sw_session_api::JobId;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The id of Analyse ▸ Filter.
pub const FILTER: &str = "analyse.filter";
/// What the ids of a filter lane's entries start with.
pub const PREFIX: &str = "filter.";
/// The id of Compute on a filter lane: the parts of the runs that wait (TL-244).
pub const COMPUTE: &str = "filter.compute";
/// The id of Remove on a filter lane.
pub const REMOVE: &str = "filter.remove";
/// The id of the entry that says what the filter passes.
pub const PASSES: &str = "filter.passes";

/// The name of a filter job's task.
pub const TASK: &str = "sw-filter";

/// The filter analysis.
pub(crate) static KIND: Kind<FilterSettingsOwned> = Kind {
    path: "session.analyses.start",
    phase: "filtering",
    task: TASK,
    producer: eventfull_filter::PRODUCER,
    max: FILTERS_MAX,
    results: |work| &work.filters,
    found: analysis::found::<Filter>,
    save: |settings| settings.filter.save,
    added: |settings| settings.filter.added,
    reads: |store, input| sw_producers::follow::follows(store, (input.run, input.track)),
    live: false,
};

/// Filters the events of lane `lane` of `input`'s track with `settings` as jobs of `actor`, a part per run on it
/// (TL-244): the parts it lacks with its own settings, else every part anew. No lane: a new one beside those the track
/// has (TL-249), over `span` alone where one is given (TL-255). The job of `input`'s part.
// spirit-level: allow(near-duplicate-fns) a kind's own entry point: one call into analysis::lane::start, as burst groups'
pub fn start<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, lane, span): (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: FilterSettingsOwned,
) -> Reply<JobId> {
    analysis::lane::start(&KIND, session, (input, (lane, span), settings), crate::follow::part::<Producer, H>)
}

/// The session's filter tracks, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<FilterInfoOwned> {
    analysis::list(&KIND, session, info)
}

/// What `session.analyses.list` says of `entry`.
fn info(entry: &Entry<FilterSettingsOwned>) -> FilterInfoOwned {
    FilterInfoOwned {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings.clone(),
        job: entry.job,
        events: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
    }
}

/// `settings` of a filter as `session.analyses.start` takes them; `None` for settings the wire cannot say.
pub fn wire(settings: FilterSettings) -> Option<FilterSettingsOwned> {
    Producer::wire_settings(settings).map(|(_, wire)| wire)
}

/// Drops lane `lane` of the filters of `input`'s track, every part: their jobs are cancelled and their runs hidden.
pub fn drop_one<H: Host>(session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    analysis::drop_one(&KIND, session, (input, lane))
}

/// Drops the filters of the events tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host>(session: &H, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The entry Analyse ▸ Filter of an events lane, which asks for the field and its range (TL-265). The lane's menu turns it off
/// where no field of the events reads as a number: that takes a read of the type or of the items.
pub fn analyse_entry() -> Offer {
    Offer {
        id: FILTER.to_owned(),
        label: "Filter".to_owned(),
        hover: "Asks for a field and its range, and keeps the events of this lane that are in it, such as CAN frames of an ID \
                range, as a lane of their own under it. Each filter is a lane of its own."
            .to_owned(),
        off: None,
        menu: vec![crate::offer::ANALYSE.to_owned()],
        checked: None,
    }
}

/// A filter lane's entries: what it passes, and Remove.
pub fn settings_entries(found: &FilterInfoOwned) -> Vec<Offer> {
    vec![
        Offer {
            id: PASSES.to_owned(),
            label: filtered(&found.settings.filter),
            hover: "The events this lane keeps: those whose field is in this range.".to_owned(),
            off: Some("Only the command session.analyses.start sets a filter".to_owned()),
            menu: vec!["Filter".to_owned()],
            checked: None,
        },
        Offer {
            id: REMOVE.to_owned(),
            label: "Remove filter".to_owned(),
            hover: "Stops filtering and takes its lane off the timeline".to_owned(),
            off: None,
            menu: Vec::new(),
            checked: None,
        },
    ]
}

/// What `filter` passes, in words: "peak over 0.25", "length 4 to 16". A bound that stands right beside a shorter number, as
/// that of `id >= 256` does, is said as that number.
pub(crate) fn filtered(filter: &FieldFilterOwned) -> String {
    let field = filter.field.as_str();
    let above = filter.above.map(|above| beside(above, above.next_up()));
    let below = filter.below.map(|below| beside(below, below.next_down()));
    match (above, below) {
        (Some(above), Some(below)) => format!("{field} {above} to {below}"),
        (Some(above), None) if above.is_in => format!("{field} from {above}"),
        (Some(above), None) => format!("{field} over {above}"),
        (None, Some(below)) if below.is_in => format!("{field} up to {below}"),
        (None, Some(below)) => format!("{field} under {below}"),
        (None, None) => format!("{field}: no bound"),
    }
}

/// A bound of a filter in words.
struct Bound {
    number: f64,
    /// Whether the number passes.
    is_in: bool,
}

impl core::fmt::Display for Bound {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.number)
    }
}

/// The bound `number`, or `inner`, the first number that passes, where that is the shorter one to say.
fn beside(number: f64, inner: f64) -> Bound {
    let is_in = inner.to_string().len() < number.to_string().len();
    Bound { number: if is_in { inner } else { number }, is_in }
}

/// `filter` with its field at `path`.
pub(crate) fn read_at(filter: FieldFilterOwned, path: String) -> FieldFilterOwned {
    let field = MaxLen::new(path).unwrap_or(filter.field);
    FieldFilterOwned { field, ..filter }
}

/// The producer's filter for that of the wire.
pub(crate) fn producer_filter(filter: &FieldFilterOwned) -> FilterOwned {
    FilterOwned {
        field: filter.field.as_str().to_owned(),
        above: filter.above,
        below: filter.below,
    }
}

/// The wire's filter for that of the producer; `None` for a field path longer than the wire takes.
pub(crate) fn wire_filter(filter: FilterOwned) -> Option<FieldFilterOwned> {
    Some(FieldFilterOwned {
        field: MaxLen::new(filter.field).ok()?,
        above: filter.above,
        below: filter.below,
    })
}

impl FollowKind for Producer {
    const SETTINGS_REFUSED: &'static str = "the filter or the span is out of range";

    type Wire = FilterSettingsOwned;

    fn kind() -> &'static Kind<FilterSettingsOwned> {
        &KIND
    }

    fn refused_settings(settings: &FilterSettingsOwned) -> Option<&'static str> {
        settings.refused()
    }

    fn field(settings: &FilterSettingsOwned) -> Option<&str> {
        Some(settings.filter.field.as_str())
    }

    fn with_field(settings: FilterSettingsOwned, path: String) -> FilterSettingsOwned {
        FilterSettingsOwned { filter: read_at(settings.filter, path), ..settings }
    }

    fn producer_settings(settings: &FilterSettingsOwned, lane: ResultLane, span: Option<TickSpan>) -> FilterSettings {
        FilterSettings {
            filter: producer_filter(&settings.filter),
            span,
            instance: lane.0,
            label: settings.label.as_ref().map(|l| l.as_str().to_owned()),
        }
    }

    /// The span it reads is the lane's, apart from its settings.
    fn wire_settings(settings: FilterSettings) -> Option<(ResultLane, FilterSettingsOwned)> {
        let label = match settings.label {
            Some(l) => Some(MaxLen::new(l).ok()?),
            None => None,
        };
        let wire = FilterSettingsOwned { filter: wire_filter(settings.filter)?, label };
        wire.refused().is_none().then_some((ResultLane(settings.instance), wire))
    }

    fn span(settings: &FilterSettings) -> Option<TickSpan> {
        settings.span
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(above: Option<f64>, below: Option<f64>) -> String {
        let field = MaxLen::new("id".to_owned()).expect("short");
        filtered(&FieldFilterOwned { field, above, below })
    }

    #[test]
    fn a_bound_is_said_as_the_number_it_was_written_as() {
        assert_eq!(said(Some(0.25), None), "id over 0.25");
        assert_eq!(said(None, Some(16.0)), "id under 16");
        assert_eq!(said(Some(0.0), Some(1.0)), "id 0 to 1");
        assert_eq!(said(Some(256.0_f64.next_down()), None), "id from 256");
        assert_eq!(said(None, Some(271.0_f64.next_up())), "id up to 271");
        assert_eq!(said(Some(256.0_f64.next_down()), Some(271.0_f64.next_up())), "id 256 to 271");
    }
}
