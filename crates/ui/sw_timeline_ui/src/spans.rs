//! Analyse span of a selection's menu (TL-255): the span of session time selected, the name of each track's submenu and
//! the call an entry sends.

use crate::analyse::{Call, Done, spectrum_view};
use sw_api::Caller;
#[cfg(not(target_arch = "wasm32"))]
use sw_api::sw_session_api::SpectrogramSettings;
use sw_api::sw_session_api::{Analyses as _, AnalysisSettingsOwned, BurstsSettings, RateSettingsOwned};
use sw_api_types::ww_si::Nanos;
use sw_api_types::{SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::{Store, describe};
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;

/// The span of session time `range` of the view's clock stands for: one tick a nanosecond from the session's zero.
/// `None` for an instant.
pub(crate) fn session_span(range: TickSpan) -> Option<TimeRange> {
    let at = |tick: Tick| SessionTime::new(Nanos::new(tick.0));
    TimeRange::new(at(range.start()), at(range.end())).ok()
}

/// What `track`'s submenu under Analyse span says: its label, and the file of its first run where it has one.
pub(crate) fn track_name(commands: &Commands, store: &Store, track: TrackId) -> String {
    let label = track_label(store, track);
    match sw_jobs::runs_over(store, track).first().and_then(|run| commands.file_of(*run)) {
        Some(file) => format!("{label} · {file}"),
        None => label,
    }
}

/// What the first run of `track` calls it.
pub(crate) fn track_label(store: &Store, track: TrackId) -> String {
    let def = |run| {
        store
            .described(run)
            .ok()?
            .tracks
            .values()
            .find(|def| describe::track_def_id(def) == track)
            .map(|def| def.label.clone())
    };
    let run = sw_jobs::runs_over(store, track).into_iter().next();
    run.and_then(def).unwrap_or_else(|| format!("track {:#x}", track.0))
}

/// The call of Analyse span entry `id` over `range` of the view's clock, said in words: the analysis of its track with
/// the default settings of its kind, over that span alone. `None` for another entry's id, or a track that no longer
/// holds what the analysis reads.
pub(crate) fn span_command(api: Caller, (id, range): (&str, TickSpan), store: &Store) -> Option<(String, Call)> {
    let (track, analysis) = sw_jobs::offers::span_chosen(id)?;
    if let Some(opened) = spectrum_view(api.clone(), store, (track, analysis)) {
        return Some(opened);
    }
    let span = session_span(range)?;
    let (input, settings, what): (TrackRef, AnalysisSettingsOwned, &str) = match analysis {
        #[cfg(not(target_arch = "wasm32"))]
        sw_jobs::spectrogram::SPECTROGRAM => {
            (sw_jobs::series::series_of(store, track)?, SpectrogramSettings::DEFAULT.into(), "Spectrogram")
        }
        sw_jobs::bursts::BURSTS => (sw_jobs::series::series_of(store, track)?, BurstsSettings::DEFAULT.into(), "Bursts"),
        sw_jobs::rate::RATE => (sw_jobs::rate::events_of(store, track)?, RateSettingsOwned::DEFAULT.into(), "Rate"),
        _ => return None,
    };
    let what = format!("{what} of the span");
    Some((what.clone(), Box::pin(spanned(api, (input, span), settings, what))))
}

/// Starts the analysis of `input` over `span` alone with `settings`, whose kind is the analysis', on a new result lane.
async fn spanned(api: Caller, (input, span): (TrackRef, TimeRange), settings: AnalysisSettingsOwned, what: String) -> Done {
    let result = api.session().analyses().start_span(&api.cx(), input, span, settings).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}
