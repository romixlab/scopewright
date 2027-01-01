//! The commands on analyses that a lane's menu or the selection's sends, each a call that ends in what the panel is told
//! ([Done]). What an entry of a menu sends is said in `analyse` and in the module of its analysis.

use sw_api::Caller;
use sw_api::sw_analyses_api::{Analyses as _, AnalysisKind, AnalysisSettingsOwned, ResultLane};
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api::sw_capture_api::JsonTextOwned;
use sw_api::sw_charts_api::Charts as _;
use sw_api::sw_session_api::JobId;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::Store;
use ww_api::prelude::MaxLen;

/// What the panel calls the command that computes a stale result again.
pub(crate) const COMPUTE_AGAIN: &str = "Compute again";

/// What the menus know of the session's analyses, from the last read.
pub(crate) type Known = sw_jobs::Known;

/// What a finished call gives the panel.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the analyses and the jobs; `failed` are the results whose job failed, and why.
    Read {
        known: Known,
        failed: Vec<(TrackId, JobId, String)>,
    },
    /// A command ended; `what` says it in words.
    Sent { what: String, result: Result<(), String> },
    /// The table at `path` is being made, or why it is not.
    Table { path: String, result: Result<(), String> },
}

/// A command sent from a lane's menu.
pub(crate) type Call = std::pin::Pin<Box<dyn std::future::Future<Output = Done> + Send>>;

/// `sent`, a call that says how it ended, under the words `what` it is said in, as a call to send.
pub(crate) fn told((what, sent): (String, sw_field_views_ui::Choosing)) -> (String, Call) {
    let said = what.clone();
    (what, Box::pin(async move { Done::Sent { what: said, result: sent.await } }))
}

/// The call that opens the Spectrum view of the series of `track` for entry `id` Spectrum (TL-291); `None` for another
/// entry, or a track that is no series of numbers. The view reads the timeline's selection, so the span entry opens the same.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spectrum_view(api: Caller, store: &Store, (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    if id != sw_jobs::spectrum::SPECTRUM {
        return None;
    }
    let input = sw_jobs::series::series_of(store, track)?;
    Some(opened(api, sw_jobs::spectrum::SPECTRUM_VIEW, WidgetSourceOwned::Track(input), "Spectrum"))
}

/// On the web no spectrum is computed (TL-291).
#[cfg(target_arch = "wasm32")]
pub(crate) fn spectrum_view(_api: Caller, _store: &Store, _on: (TrackId, &str)) -> Option<(String, Call)> {
    None
}

/// Opens a widget of kind `kind` on `source` in the layout, said in words as `what`, as a call to send.
pub(crate) fn opened(api: Caller, kind: &'static str, source: WidgetSourceOwned, what: &str) -> (String, Call) {
    (what.to_owned(), Box::pin(open(api, kind, source, what.to_owned())))
}

/// Starts the analysis of `input` with the default `settings` of its kind on a result lane beside those it has
/// (TL-249), said in words as `what`, as a call to send.
pub(crate) fn begun(api: Caller, input: TrackRef, settings: AnalysisSettingsOwned, what: &str) -> (String, Call) {
    (what.to_owned(), Box::pin(started(api, (input, None), settings, what.to_owned())))
}

/// Starts the analysis of `input` with `settings`, whose kind is the analysis', on result lane `lane`, a new one with
/// none.
pub(crate) async fn started(
    api: Caller,
    (input, lane): (TrackRef, Option<ResultLane>),
    settings: AnalysisSettingsOwned,
    what: String,
) -> Done {
    let result = api.session().analyses().start(&api.cx(), input, lane, settings).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}

/// Opens a widget of kind `kind` on `source` in the layout.
async fn open(api: Caller, kind: &'static str, source: WidgetSourceOwned, what: String) -> Done {
    let result = match MaxLen::new(kind.to_owned()) {
        Ok(kind) => {
            let opened = api.layouts().open_widget(&api.cx(), kind, Some(source), None, None, None).await;
            opened.map(drop).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    };
    Done::Sent { what, result }
}

/// Opens `chart` in the layout.
pub(crate) async fn open_chart(api: Caller, chart: sw_chart_tracks::Spec, what: String) -> Done {
    let result = match MaxLen::new(chart.json().to_string()) {
        Ok(json) => {
            let opened = api.charts().open(&api.cx(), JsonTextOwned { json }, None).await;
            opened.map(drop).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    };
    Done::Sent { what, result }
}

/// Computes the stale result of derived track `track` again.
pub(crate) async fn recompute(api: Caller, track: TrackId, what: String) -> Done {
    let result = api.session().analyses().recompute(&api.cx(), track).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}

/// Keeps derived track `output` with the project.
pub(crate) async fn keep(api: Caller, output: TrackRef, what: String) -> Done {
    let result = api.session().analyses().keep(&api.cx(), output).await;
    Done::Sent { what, result: result.map_err(|e| e.to_string()) }
}

/// The command of entry `id` of a result lane whose menu holds only Compute and Remove (`ids`), such as a filter's, over lane `lane` of `input`, said in words, as a call to send.
pub(crate) fn compute_or_remove(
    api: Caller,
    (analysis, [compute, remove]): (Analysis, [&str; 2]),
    (input, lane, settings): (TrackRef, ResultLane, AnalysisSettingsOwned),
    id: &str,
) -> Option<(String, Call)> {
    if id == remove {
        return Some(removed(api, analysis, (input, lane)));
    }
    (id == compute).then(|| {
        let what = format!("Compute waiting {}s", analysis.name());
        (what.clone(), Box::pin(started(api, (input, Some(lane)), settings, what)) as Call)
    })
}

/// An analysis whose result a lane's Remove drops.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Analysis {
    /// The bursts of a series (TL-15).
    Bursts,
    /// The rate of an events lane (TL-17).
    Rate,
    /// A filter track of an events lane (TL-263).
    Filter,
    /// The heat map of an events lane (TL-264).
    HeatMap,
    /// The packets of a capture that pass a filter (NET-7).
    Packets,
    /// The decays and the groups of bursts (TL-388).
    BurstGroups,
    /// An operator on a series, such as one of its channels (TL-283).
    Operator,
    /// An analysis script of the project (SCR-4).
    Script,
    /// A decoder or an analysis of a program on this PC (DEC-7).
    Program,
    /// The spectrogram of a series (TL-10).
    Spectrogram,
}

/// The call that drops result lane `lane` of `analysis` of track `input`, said in words, as a call to send.
pub(crate) fn removed(api: Caller, analysis: Analysis, on: (TrackRef, ResultLane)) -> (String, Call) {
    let what = format!("Remove {}", analysis.name());
    (what.clone(), Box::pin(remove(api, analysis, on, what)))
}

impl Analysis {
    /// Its name in a command's words: "bursts", "heat map".
    const fn name(self) -> &'static str {
        match self {
            Self::Bursts => "bursts",
            Self::Rate => "rate",
            Self::Filter => "filter",
            Self::HeatMap => "heat map",
            Self::Packets => "packet lane",
            Self::BurstGroups => "burst group",
            Self::Operator => "operator track",
            Self::Script => "script track",
            Self::Program => "program track",
            Self::Spectrogram => "spectrogram",
        }
    }

    /// Its kind in the session's commands.
    const fn kind(self) -> AnalysisKind {
        match self {
            Self::Bursts => AnalysisKind::Bursts,
            Self::Rate => AnalysisKind::Rate,
            Self::Filter => AnalysisKind::Filter,
            Self::HeatMap => AnalysisKind::HeatMap,
            Self::Packets => AnalysisKind::Packets,
            Self::BurstGroups => AnalysisKind::BurstGroups,
            Self::Operator => AnalysisKind::Operator,
            Self::Script => AnalysisKind::Script,
            Self::Program => AnalysisKind::Program,
            Self::Spectrogram => AnalysisKind::Spectrogram,
        }
    }
}

/// Drops result lane `lane` of `analysis` of `input`.
async fn remove(api: Caller, analysis: Analysis, (input, lane): (TrackRef, ResultLane), what: String) -> Done {
    let (session, cx) = (api.session(), api.cx());
    let result = session.analyses().drop(&cx, input, analysis.kind(), lane).await;
    Done::Sent { what, result: result.map_err(|e| e.to_string()) }
}
