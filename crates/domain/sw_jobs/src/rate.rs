//! `session.analyses.start` of a rate: the events of an events track counted per window as a job (TL-17).
//!
//! The job is one of the analyses (module `analysis`): a result per run of an events track, a part of its lane, its run
//! shown over its series track at once, growing as windows close. A filter on a field of a quantity type needs the API
//! snapshot its items' bundle leaves out (a burst's peak is an `exact_units` `Fixed`): the session's [Host::snapshots]
//! finds them.

use crate::analysis::{self, Entry, Kind, Stepped};
use crate::offers::{Offer, choice};
use crate::producer::Recorded;
use crate::producer::rate::{Rate, RateFilter, RateSettings};
use crate::work::{Host, Reply, UNREAD, settings_refused};
use eventfull_rate::{Error as RateError, FieldError as RateFieldError};
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TimeRange, TrackId, TrackRef};
use sw_capture::TickSpan;
use sw_capture::eventfull_store::Store;
use sw_session_api::{JobId, RATES_MAX, RateFilterOwned, RateInfoOwned, RateSettingsOwned, ResultLane, SessionError};
use wire_weaver::call::{CallError, Error};
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// The id of Analyse ▸ Rate.
pub const RATE: &str = "analyse.rate";
/// What the ids of a rate lane's entries start with.
pub const PREFIX: &str = "rate.";
/// The id of Compute on a rate lane: the parts of the runs that wait (TL-244).
pub const COMPUTE: &str = "rate.compute";
/// The id of Remove on a rate lane.
pub const REMOVE: &str = "rate.remove";
/// The id of the entry that says the filter.
pub const FILTER: &str = "rate.filter";
/// The windows and steps the menu offers, in nanoseconds: 10 ms to 1 h.
const SPANS: [u64; 8] = [
    10_000_000,
    100_000_000,
    1_000_000_000,
    10_000_000_000,
    60_000_000_000,
    600_000_000_000,
    3_600_000_000_000,
    86_400_000_000_000,
];

/// The name of a rate job's task.
pub const TASK: &str = "sw-rate";

/// The rate analysis.
pub(crate) static KIND: Kind<RateSettingsOwned> = Kind {
    path: "session.analyses.start",
    phase: "counting",
    task: TASK,
    producer: eventfull_rate::PRODUCER,
    max: RATES_MAX,
    results: |work| &work.rates,
    found: analysis::found::<Rate>,
    save: |settings| settings.rate.save,
    added: |settings| settings.rate.added,
    reads: |store, input| Rate::reads(store, (input.run, input.track)),
};

impl analysis::Producer for Rate {
    type Error = RateError;

    fn run(&self) -> RunId {
        Self::run(self)
    }

    fn written(&self) -> u64 {
        self.windows()
    }

    fn step(&mut self) -> Result<Stepped, RateError> {
        let read = Self::step(self)?;
        Ok(Stepped::of(read.read, read.sealed))
    }

    fn finish(self) -> Result<u64, RateError> {
        Self::finish(self).map(|(_, windows)| windows)
    }
}

impl analysis::Recording for Rate {
    type Settings = RateSettings;
    type Wire = RateSettingsOwned;

    fn recorded(store: &Store, run: RunId) -> Option<Recorded<RateSettings>> {
        Self::of_run(store, run)
    }

    fn read(settings: &RateSettings) -> Option<TickSpan> {
        settings.span
    }

    fn wire(settings: RateSettings) -> Option<(ResultLane, RateSettingsOwned)> {
        wire(settings)
    }
}

/// Counts the events of lane `lane` of `input`'s track with `settings` as jobs of `actor`, a part per run on it
/// (TL-244): the parts it lacks with its own settings, else every part anew. No lane: a new one beside those the track
/// has (TL-249), over `span` alone where one is given (TL-255). The job of `input`'s part.
pub fn start<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, lane, span): (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: RateSettingsOwned,
) -> Reply<JobId> {
    analysis::lane::start(&KIND, session, (input, (lane, span), settings), part)
}

/// Counts the events of `input`'s run alone, a part of lane `lane` over `span`, in place of a result before.
pub(crate) fn part<H: Host>(
    (session, actor): (&Arc<H>, ActorId),
    input: TrackRef,
    (lane, span, settings): (ResultLane, Option<TimeRange>, RateSettingsOwned),
) -> Reply<JobId> {
    if let Some(why) = settings.refused() {
        return Err(settings_refused(why));
    }
    let snapshots = session.snapshots();
    analysis::start(&KIND, (session, actor), (input, (lane, span), settings.clone()), |captures, options, window| {
        let counted = producer(&settings, (lane, window.read));
        let resolve = |version: &_| snapshots.and_then(|resolver| resolver.snapshot(version));
        let rate = Rate::begin(captures.store(), (input.run, input.track), (&counted, options), (window.range, &resolve));
        let rate = rate.map_err(|e| refused(&e, snapshots.is_some()))?;
        let track = rate.track();
        Ok((rate, track))
    })
}

/// Counts again the part of a lane a project's recipe names: its producer's `settings` in shrink_wrap bytes, over
/// `input`, on the lane they name.
pub(crate) fn again<H: Host>(session: (&Arc<H>, ActorId), (input, settings): (TrackRef, &[u8])) -> Reply<JobId> {
    let settings = RateSettings::from_ww_bytes_owned(settings).ok().ok_or_else(|| settings_refused(UNREAD))?;
    let span = analysis::span::of_recipe(&**session.0, input.run, settings.span)?;
    let (lane, settings) = wire(settings).ok_or_else(|| settings_refused(UNREAD))?;
    part(session, input, (lane, span, settings))
}

/// The session's rate results, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<RateInfoOwned> {
    analysis::list(&KIND, session, info)
}

/// What `session.analyses.list` says of `entry`.
fn info(entry: &Entry<RateSettingsOwned>) -> RateInfoOwned {
    RateInfoOwned {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings.clone(),
        job: entry.job,
        windows: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
    }
}

/// Drops lane `lane` of the rates of `input`'s track, every part: their jobs are cancelled and their runs hidden.
pub fn drop_one<H: Host>(session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    analysis::drop_one(&KIND, session, (input, lane))
}

/// Drops the rates of the events tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host>(session: &H, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The events track `track` of a run the store shows; `None` for a track the rate does not read.
pub fn events_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    crate::offers::runs_over(store, track)
        .into_iter()
        .find(|run| Rate::reads(store, (*run, track)))
        .map(|run| TrackRef { run, track })
}

/// The entry Analyse ▸ Rate of an events lane; a rate counted again beside one it has is a lane of its own (TL-249).
pub fn analyse_entry() -> Offer {
    let every = crate::offers::time_words(RateSettingsOwned::DEFAULT.window);
    Offer {
        id: RATE.to_owned(),
        label: "Rate".to_owned(),
        hover: format!(
            "Counts this lane's events per window of {every} in the background, as a series lane: how many start in \
             each window. Its window and step are in that lane's menu. A rate counted again beside one it has is a \
             lane of its own, with its own settings."
        ),
        off: None,
        menu: vec![crate::offers::ANALYSE.to_owned()],
        checked: None,
    }
}

/// A rate lane's entries: its window and step, ticked where they hold, its filter, and Remove.
pub fn settings_entries(rate: &RateInfoOwned, running: bool) -> Vec<Offer> {
    let now = &rate.settings;
    let again = if running {
        "It is being counted: a change starts again."
    } else {
        "A change counts again."
    };
    let mut entries = Vec::new();
    for window in crate::bursts::offered(&SPANS, Some(now.window.get())) {
        let words = crate::offers::time_words(Nanos::new(window));
        let hover = format!("Counts the events that start in each {words}. {again}");
        entries.push(choice(format!("rate.window.{window}"), words, hover, ("Window", now.window.get() == window)));
    }
    for step in crate::bursts::offered(&SPANS, Some(now.step.get())) {
        let words = crate::offers::time_words(Nanos::new(step));
        let hover = format!(
            "A window starts every {words}: under the window they overlap and smooth the rate, over it the events \
             between windows are not counted. {again}"
        );
        entries.push(choice(format!("rate.step.{step}"), words, hover, ("Step", now.step.get() == step)));
    }
    entries.push(Offer {
        id: FILTER.to_owned(),
        label: now.filter.as_ref().map_or_else(|| "Every event".to_owned(), filtered),
        hover: "The events it counts. A change of the window or the step keeps the filter.".to_owned(),
        off: Some("Only the command session.analyses.start sets a filter".to_owned()),
        menu: vec!["Filter".to_owned()],
        checked: None,
    });
    entries.push(Offer {
        id: REMOVE.to_owned(),
        label: "Remove rate".to_owned(),
        hover: "Stops counting and takes its lane off the timeline; Analyse ▸ Rate on the events counts them again".to_owned(),
        off: None,
        menu: Vec::new(),
        checked: None,
    });
    entries
}

/// What `filter` passes, in words: "peak over 0.25", "length 4 to 16".
fn filtered(filter: &RateFilterOwned) -> String {
    let field = filter.field.as_str();
    match (filter.above, filter.below) {
        (Some(above), Some(below)) => format!("{field} {above} to {below}"),
        (Some(above), None) => format!("{field} over {above}"),
        (None, Some(below)) => format!("{field} under {below}"),
        (None, None) => format!("{field}: no bound"),
    }
}

/// `settings` with the change of entry `id`; `None` for an id of no setting.
pub fn changed(settings: &RateSettingsOwned, id: &str) -> Option<RateSettingsOwned> {
    let (kind, value) = id.strip_prefix(PREFIX)?.split_once('.')?;
    let span = Nanos::new(value.parse().ok()?);
    match kind {
        "window" => Some(RateSettingsOwned { window: span, ..settings.clone() }),
        "step" => Some(RateSettingsOwned { step: span, ..settings.clone() }),
        _ => None,
    }
}

/// The producer's settings for those of the wire, of the result on lane `lane` that reads `span` of its input alone.
fn producer(settings: &RateSettingsOwned, (lane, span): (ResultLane, Option<TickSpan>)) -> RateSettings {
    let filter = settings.filter.as_ref().map(|f| RateFilter {
        field: f.field.as_str().to_owned(),
        above: f.above,
        below: f.below,
    });
    RateSettings {
        window: settings.window,
        step: settings.step,
        filter,
        span,
        instance: lane.0,
    }
}

/// The wire's settings for those of the producer and the result lane their instance names; `None` for those the wire
/// refuses. The span it reads is the lane's, apart from its settings.
fn wire(settings: RateSettings) -> Option<(ResultLane, RateSettingsOwned)> {
    let filter = match settings.filter {
        Some(f) => Some(RateFilterOwned {
            field: MaxLen::new(f.field).ok()?,
            above: f.above,
            below: f.below,
        }),
        None => None,
    };
    let wire = RateSettingsOwned { window: settings.window, step: settings.step, filter };
    wire.refused().is_none().then_some((ResultLane(settings.instance), wire))
}

/// The answer to a rate that did not begin; `resolving` tells whether the app gave a resolver of snapshots.
fn refused(error: &RateError, resolving: bool) -> CallError<SessionError> {
    analysis::failed(&KIND, error);
    match error {
        RateError::Input(_) => CallError::Api(SessionError::NotEvents),
        RateError::Settings(_) => settings_refused("window or step out of range at the input's clock"),
        RateError::Field(RateFieldError::Skipped(_)) if !resolving => {
            settings_refused("the filter's field needs API snapshots; none given")
        }
        RateError::Field(_) => settings_refused("the filter's field is not read from the events"),
        other => Error::internal(other.to_string()).into(),
    }
}

#[cfg(test)]
mod offers_tests {
    use super::*;

    /// The rate of an events track, counted with `settings`.
    fn info(settings: RateSettingsOwned) -> RateInfoOwned {
        let input = TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) };
        RateInfoOwned {
            span: None,
            input,
            lane: ResultLane(0),
            settings,
            job: None,
            windows: Count::new(0),
            output: TrackRef { track: TrackId(2), ..input },
        }
    }

    #[test]
    fn the_window_and_the_step_are_ticked_once_and_a_change_keeps_the_filter() {
        let field = MaxLen::<String, { sw_session_api::FIELD_PATH_MAX }>::new("peak".to_owned()).expect("short");
        let filter = RateFilterOwned { field, above: Some(0.25), below: None };
        let now = RateSettingsOwned { filter: Some(filter.clone()), ..RateSettingsOwned::DEFAULT };
        let entries = settings_entries(&info(now.clone()), false);
        for menu in ["Window", "Step"] {
            let ticked = entries.iter().filter(|e| e.menu == [menu] && e.checked == Some(true)).count();
            assert_eq!(ticked, 1, "{menu}");
        }
        for entry in entries.iter().filter(|e| e.menu == ["Window"] || e.menu == ["Step"]) {
            let next = changed(&now, &entry.id).expect("a setting");
            assert_eq!((next.refused(), next.filter.as_ref()), (None, Some(&filter)), "{}", entry.id);
        }
        let said = entries.iter().find(|e| e.id == FILTER).expect("the filter");
        assert_eq!((said.label.as_str(), said.off.is_some()), ("peak over 0.25", true));
    }

    #[test]
    fn a_window_off_the_list_is_listed_too() {
        let odd = RateSettingsOwned::every(Nanos::new(250_000_000), Nanos::new(1_500));
        let entries = settings_entries(&info(odd), false);
        let window = entries.iter().find(|e| e.id == "rate.window.250000000").expect("the window that holds");
        assert_eq!((window.label.as_str(), window.checked), ("250 ms", Some(true)));
        let step = entries.iter().find(|e| e.id == "rate.step.1500").expect("the step that holds");
        assert_eq!(step.label, "1500 ns");
    }

    #[test]
    fn spans_read_in_words() {
        let words = [
            1_000,
            250_000_000,
            1_500_000_000,
            600_000_000_000,
            86_400_000_000_000,
            90_000_000_000,
        ]
        .map(|n| crate::offers::time_words(Nanos::new(n)));
        assert_eq!(words, ["1 µs", "250 ms", "1.5 s", "10 min", "24 h", "90 s"]);
    }
}
