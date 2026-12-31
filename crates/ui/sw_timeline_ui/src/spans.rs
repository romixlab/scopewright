//! Analyse span of a selection's menu (TL-255): the span of session time selected, the name of each track's submenu and
//! the call an entry sends. The entries of a result lane's span (TL-361): the calls that give it another or show it.

use crate::analysis_calls::{COMPUTE_AGAIN, Call, Done, spectrum_view};
use sw_api::Caller;
#[cfg(not(target_arch = "wasm32"))]
use sw_api::sw_analyses_api::SpectrogramSettings;
use sw_api::sw_analyses_api::{Analyses as _, AnalysisSettingsOwned, BurstsSettings, RateSettingsOwned};
use sw_api_types::ww_si::Nanos;
use sw_api_types::{SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::TickSpan;
use sw_capture::eventfull_store::Store;
use sw_jobs::program::ProgramSource;
use sw_jobs::respan::Entry;
use sw_linked_ui::linked::session_span;

/// What the panel calls the command that computes a result lane over its whole track.
const WHOLE: &str = "Compute the whole track";
/// What the panel calls the command that computes a result lane over the selection.
const SELECTION: &str = "Compute the selection";
/// What the panel calls the command that shows a result lane's span.
const SHOW: &str = "Show it";
/// Show it leaves this part of the span free on either side, so both its ends are in view.
const MARGIN_PARTS: i64 = 10;

/// The call of Analyse span entry `id` over `range` of the view's clock, said in words: the analysis of its track with
/// the default settings of its kind, over that span alone. `None` for another entry's id, or a track that no longer
/// holds what the analysis reads.
pub(crate) fn span_command(
    api: Caller,
    (id, range): (&str, TickSpan),
    (store, programs): (&Store, &[ProgramSource]),
) -> Option<(String, Call)> {
    let (track, analysis) = sw_jobs::offers::span_chosen(id)?;
    if let Some(opened) = spectrum_view(api.clone(), store, (track, analysis)) {
        return Some(opened);
    }
    let span = session_span(range)?;
    let (input, settings, what) = analysis_over(store, programs, (track, analysis))?;
    let what = format!("{what} of the span");
    Some((what.clone(), Box::pin(spanned(api, (input, span), settings, what))))
}

/// What the entry `analysis` over a span of `track` starts: its input, the default settings of its kind, and its name in
/// words. `None` for another entry, or a track that no longer holds what the analysis reads.
fn analysis_over(
    store: &Store,
    programs: &[ProgramSource],
    (track, analysis): (TrackId, &str),
) -> Option<(TrackRef, AnalysisSettingsOwned, &'static str)> {
    Some(match analysis {
        #[cfg(not(target_arch = "wasm32"))]
        sw_jobs::spectrogram::SPECTROGRAM => {
            (sw_jobs::series::series_of(store, track)?, SpectrogramSettings::DEFAULT.into(), "Spectrogram")
        }
        sw_jobs::bursts::BURSTS => (sw_jobs::series::series_of(store, track)?, BurstsSettings::DEFAULT.into(), "Bursts"),
        sw_jobs::rate::RATE => (sw_jobs::rate::events_of(store, track)?, RateSettingsOwned::DEFAULT.into(), "Rate"),
        _ => (
            sw_jobs::programmed::input_of(store, track)?,
            crate::programmed::chosen(programs, analysis)?,
            "Program",
        ),
    })
}

/// Starts the analysis of `input` over `span` alone with `settings`, whose kind is the analysis', on a new result lane.
async fn spanned(api: Caller, (input, span): (TrackRef, TimeRange), settings: AnalysisSettingsOwned, what: String) -> Done {
    let result = api.session().analyses().start_span(&api.cx(), input, span, settings).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}

/// Whether a toast tells that command `what` was refused: one on a lane that shows its result as before, or one that opens
/// a view.
pub(crate) fn told(what: &str) -> bool {
    [COMPUTE_AGAIN, WHOLE, SELECTION, crate::packet_rows::PACKETS].contains(&what)
}

/// The call of `entry` of the result lane of `track`, said in words: `covered` is the span it covers alone, `selection`
/// the one selected. `None` where the entry needs a span and there is none.
pub(crate) fn respan_command(
    api: Caller,
    (track, entry): (TrackId, Entry),
    (covered, selection): (Option<TimeRange>, Option<TimeRange>),
) -> Option<(String, Call)> {
    Some(match entry {
        Entry::Whole => (WHOLE.to_owned(), Box::pin(respanned(api, (track, None), WHOLE))),
        Entry::Selection => (SELECTION.to_owned(), Box::pin(respanned(api, (track, Some(selection?)), SELECTION))),
        Entry::Show => (SHOW.to_owned(), Box::pin(shown(api, with_margin(covered?)))),
    })
}

/// Gives the result lane of `track` the span, the whole track with `None`.
async fn respanned(api: Caller, (track, span): (TrackId, Option<TimeRange>), what: &str) -> Done {
    let result = api.session().analyses().set_span(&api.cx(), track, span).await;
    Done::Sent {
        what: what.to_owned(),
        result: result.map(drop).map_err(|e| e.to_string()),
    }
}

/// Shows `range` in the session's view, which the timeline follows.
async fn shown(api: Caller, range: TimeRange) -> Done {
    let result = api.view().show(&api.cx(), range, None).await;
    Done::Sent {
        what: SHOW.to_owned(),
        result: result.map(drop).map_err(|e| e.to_string()),
    }
}

/// `span` with its margin on either side.
fn with_margin(span: TimeRange) -> TimeRange {
    let (start, end) = (span.start.raw(), span.end.raw());
    let margin = end.saturating_sub(start) / MARGIN_PARTS;
    let at = |raw: i64| SessionTime::new(Nanos::new(raw));
    TimeRange::new(at(start.saturating_sub(margin)), at(end.saturating_add(margin))).unwrap_or(span)
}
