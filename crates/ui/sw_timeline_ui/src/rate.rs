//! The rate of an events lane from its menu (TL-17). Any events lane's menu (bursts, decoded frames, edges, log lines)
//! offers Analyse ▸ Rate: the events are counted per window in the background and show as a series lane, a count per
//! window. That lane's own menu holds the window and the step, each ticked where it holds, and Remove; a change counts
//! them again and keeps the filter an agent set.

use crate::analyse::{ANALYSE, Call, Done, choice, time_words};
use crate::bursts::offered;
use eventfull_timeline::widget::LaneAction;
use sw_api::sw_session_api::{RateFilterOwned, RateInfoOwned, RateSettingsOwned};
use sw_api_types::ww_si::Nanos;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::Rate;
use sw_capture::eventfull_store::Store;
use sw_panels::Api;
use wire_weaver::CallContext;

/// The id of Analyse ▸ Rate.
pub(crate) const RATE: &str = "analyse.rate";
/// What the ids of a rate lane's entries start with.
pub(crate) const PREFIX: &str = "rate.";
/// The id of Remove on a rate lane.
const REMOVE: &str = "rate.remove";
/// The id of the entry that says the filter.
const FILTER: &str = "rate.filter";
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

/// The events track `track` of a run the store shows; `None` for a track the rate does not read.
pub(crate) fn events_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    crate::analyse::runs_over(store, track)
        .into_iter()
        .find(|run| Rate::reads(store, (*run, track)))
        .map(|run| TrackRef { run, track })
}

/// The entry Analyse ▸ Rate of an events lane; off when it has a rate already.
pub(crate) fn analyse_entry(has: bool) -> LaneAction {
    let every = time_words(RateSettingsOwned::DEFAULT.window);
    LaneAction {
        id: RATE.to_owned(),
        label: "Rate".to_owned(),
        hover: format!(
            "Counts this lane's events per window of {every} in the background, as a series lane: how many start in \
             each window. Its window and step are in that lane's menu."
        ),
        off: has.then(|| "It has one: the rate lane. Its menu holds the window, the step and Remove.".to_owned()),
        menu: vec![ANALYSE.to_owned()],
        checked: None,
    }
}

/// A rate lane's entries: its window and step, ticked where they hold, its filter, and Remove.
pub(crate) fn settings_entries(rate: &RateInfoOwned, running: bool) -> Vec<LaneAction> {
    let now = &rate.settings;
    let again = if running {
        "It is being counted: a change starts again."
    } else {
        "A change counts again."
    };
    let mut entries = Vec::new();
    for window in offered(&SPANS, Some(now.window.get())) {
        let words = time_words(Nanos::new(window));
        let hover = format!("Counts the events that start in each {words}. {again}");
        entries.push(choice(format!("rate.window.{window}"), words, hover, ("Window", now.window.get() == window)));
    }
    for step in offered(&SPANS, Some(now.step.get())) {
        let words = time_words(Nanos::new(step));
        let hover = format!(
            "A window starts every {words}: under the window they overlap and smooth the rate, over it the events \
             between windows are not counted. {again}"
        );
        entries.push(choice(format!("rate.step.{step}"), words, hover, ("Step", now.step.get() == step)));
    }
    entries.push(LaneAction {
        id: FILTER.to_owned(),
        label: now.filter.as_ref().map_or_else(|| "Every event".to_owned(), filtered),
        hover: "The events it counts. A change of the window or the step keeps the filter.".to_owned(),
        off: Some("Only the command session.count_rate sets a filter".to_owned()),
        menu: vec!["Filter".to_owned()],
        checked: None,
    });
    entries.push(LaneAction {
        id: REMOVE.to_owned(),
        label: "Remove rate".to_owned(),
        hover: "Stops counting and takes its lane off the timeline; Analyse ▸ Rate on the events counts them again".to_owned(),
        ..LaneAction::default()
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

/// The command of entry `id` of the lane of `rate`, said in words, as a call to send.
pub(crate) fn command(api: Api, rate: &RateInfoOwned, id: &str) -> Option<(String, Call)> {
    if id == REMOVE {
        let what = "Remove rate".to_owned();
        return Some((what.clone(), Box::pin(remove(api, rate.input, what))));
    }
    let settings = changed(&rate.settings, id)?;
    let what = "New rate settings".to_owned();
    Some((what.clone(), Box::pin(count(api, rate.input, settings, what))))
}

/// Counts the events of track `input` with the default settings, said in words, as a call to send.
pub(crate) fn begin(api: Api, input: TrackRef) -> (String, Call) {
    let what = "Rate".to_owned();
    (what.clone(), Box::pin(count(api, input, RateSettingsOwned::DEFAULT, what)))
}

/// Counts the events of `input` with `settings`.
async fn count(api: Api, input: TrackRef, settings: RateSettingsOwned, what: String) -> Done {
    let result = api.session().count_rate(&CallContext::local(), input, settings).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}

/// Drops the rate of `input`.
async fn remove(api: Api, input: TrackRef, what: String) -> Done {
    let result = api.session().drop_rate(&CallContext::local(), input).await;
    Done::Sent { what, result: result.map_err(|e| e.to_string()) }
}

/// `settings` with the change of entry `id`; `None` for an id of no setting.
fn changed(settings: &RateSettingsOwned, id: &str) -> Option<RateSettingsOwned> {
    let (kind, value) = id.strip_prefix(PREFIX)?.split_once('.')?;
    let span = Nanos::new(value.parse().ok()?);
    match kind {
        "window" => Some(RateSettingsOwned { window: span, ..settings.clone() }),
        "step" => Some(RateSettingsOwned { step: span, ..settings.clone() }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_session_api::FIELD_PATH_MAX;
    use sw_api_types::RunId;
    use sw_api_types::ww_si::Count;
    use ww_api::prelude::MaxLen;

    /// The rate of an events track, counted with `settings`.
    fn info(settings: RateSettingsOwned) -> RateInfoOwned {
        let input = TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) };
        RateInfoOwned {
            input,
            settings,
            job: None,
            windows: Count::new(0),
            output: TrackRef { track: TrackId(2), ..input },
        }
    }

    #[test]
    fn the_window_and_the_step_are_ticked_once_and_a_change_keeps_the_filter() {
        let field = MaxLen::<String, FIELD_PATH_MAX>::new("peak".to_owned()).expect("short");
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
        .map(|n| time_words(Nanos::new(n)));
        assert_eq!(words, ["1 µs", "250 ms", "1.5 s", "10 min", "24 h", "90 s"]);
    }
}
