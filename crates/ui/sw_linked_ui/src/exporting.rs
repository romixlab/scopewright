//! What a view offers the export window, and "Export…" in a lane's menu, which offers all a file can hold of the lane
//! (FILE-15).

use crate::linked;
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use eventfull_view::ViewState;
use std::sync::Arc;
use sw_api::sw_exports_api::{
    ExportWhatOwned, FramesExportOwned, ItemsExport, LevelsExportOwned, SeriesExportOwned, SpectrogramExport, SpectrumExportOwned,
};
use sw_api::sw_session_api::SpectrumWindow;
use sw_api_types::ww_si::Nanos;
use sw_api_types::{RunId, SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::{Captures, Tick, TickSpan};
use sw_commands::Commands;
use sw_export_ui::{ExportRequest, ExportSource, FilmView, First, RunChoice, ViewSpans};
use sw_module_menus::{lane_export, span_export};
use sw_sound::SpectrumSettings;
use ww_api::prelude::MaxLen;

/// The id of the entry in a lane's menu.
const ENTRY: &str = "export";
/// The whole of a session's clock, short of its ends so that a track's own clock can be moved on it.
const ALL_TIME: (Tick, Tick) = (Tick(i64::MIN / 4), Tick(i64::MAX / 4));

/// `span` in session time: a tick of the session's clock is a nanosecond.
pub(crate) fn range(span: TickSpan) -> TimeRange {
    TimeRange { start: time(span.start()), end: time(span.end()) }
}

/// `range` on the session's clock.
pub(crate) fn ticks(range: TimeRange) -> Option<TickSpan> {
    TickSpan::new(Tick(range.start.raw()), Tick(range.end.raw()))
}

fn time(at: Tick) -> SessionTime {
    SessionTime::new(Nanos::new(at.0))
}

/// The spans of a view of `captures`: the one `selected`, `about` saying what that is, and what the timeline shows.
pub(crate) fn spans(ctx: &egui::Context, captures: &Captures, (selected, about): (Option<TickSpan>, &'static str)) -> ViewSpans {
    let window = linked::view_context(ctx, captures.clock().key()).get().1.window;
    let visible = window
        .ok_or_else(|| "No timeline shows a span yet".to_owned())
        .and_then(|window| window.visible(captures.clock()).map_err(|error| error.to_string()));
    ViewSpans {
        selection: selected.map(range).ok_or_else(|| "Nothing is selected on the timeline".to_owned()),
        about_selection: about,
        visible: visible.map(range),
    }
}

/// The spans of the timeline drawn as `view`.
fn spans_of(view: &ViewState) -> ViewSpans {
    let selected = view.selection().range().filter(|span| !span.is_instant());
    ViewSpans {
        selection: selected.map(range).ok_or_else(|| "Nothing is selected on the timeline".to_owned()),
        about_selection: "The span selected on the timeline",
        visible: view.window().visible(view.clock()).map(range).map_err(|error| error.to_string()),
    }
}

/// Why no data of `captures` can be exported while the project of `commands` is in front.
pub(crate) fn other_project(commands: &Commands, captures: &Captures) -> Option<&'static str> {
    let is_front = Arc::ptr_eq(captures.store(), commands.captures().store());
    (!is_front).then_some("This view shows another project than the one in front: bring its project to the front to export its data")
}

/// What another view offers to export of the session it shows.
pub struct Exported {
    /// The tracks it named.
    pub sources: Vec<ExportSource>,
    /// The spans of the timeline.
    pub spans: ViewSpans,
    /// Every lane of the project with its name, those named first.
    pub lanes: Vec<(TrackId, String)>,
}

/// What a view of `tracks` in the session of `commands` offers to export, in the window of `ctx`.
pub fn exported(ctx: &egui::Context, commands: &Commands, tracks: &[TrackId]) -> Exported {
    let captures = commands.captures();
    let others = captures.store().all_layers().into_keys().filter(|other| !tracks.contains(other));
    let lanes = tracks.iter().copied().chain(others);
    let selected = linked::view_context(ctx, captures.clock().key()).get().1.selection.range();
    let selected = selected.filter(|span| !span.is_instant());
    Exported {
        sources: tracks.iter().map(|track| source(commands, &captures, *track)).collect(),
        spans: spans(ctx, &captures, (selected, "The span selected on the timeline")),
        lanes: lanes.map(|track| (track, crate::names::lane_name(&captures, track))).collect(),
    }
}

/// The entries of `rest` in a lane's menu and after them "Export…".
pub(crate) fn offered_on_lane(rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest(lane);
        entries.push(LaneAction {
            id: ENTRY.to_owned(),
            label: "Export…".to_owned(),
            hover: "Writes the lane to a file, its data or a picture of it: asks what of it, the span, the format and where to".to_owned(),
            ..LaneAction::default()
        });
        entries
    })
}

/// The entry of a lane's menu that exports it, of those chosen `on_lane` and over a span: "Export…" or the format of a module
/// (DATA-25). One over a span is that of its lane, as the window offers the span selected first.
pub(crate) fn chosen(on_lane: Option<&LaneActionChosen>, over_span: Option<&str>) -> Option<LaneActionChosen> {
    let is_export = |entry: &&LaneActionChosen| entry.id == ENTRY || lane_export(&entry.id).is_some();
    on_lane.filter(is_export).cloned().or_else(|| {
        let (track, id) = span_export(over_span?)?;
        Some(LaneActionChosen { track: track.into(), id })
    })
}

/// What the lane of the entry `chosen` offers to export of the session of `commands`, shown in `view`.
pub(crate) fn of_lane(
    commands: &Commands,
    (captures, view): (&Captures, &ViewState),
    (chosen, picture): (&LaneActionChosen, sw_export_ui::PictureRequest),
) -> ExportRequest {
    let track = chosen.track.track;
    let source = source(commands, captures, track);
    let no_data = if chosen.track.project.is_some() {
        Some("The lane is of a compared project: open that project to export it")
    } else if source.whats.is_empty() {
        Some("The lane holds no recording yet")
    } else {
        None
    };
    ExportRequest {
        sources: vec![source],
        picture,
        first: lane_export(&chosen.id).map_or(First::Track, |format| First::Format(format.to_owned())),
        spans: spans_of(view),
        no_data: no_data.map(str::to_owned),
        film: no_data.map_or(Ok(FilmView::Lane(track)), Err),
    }
}

/// What can be exported of the lane of `track` in `captures`, those of the session of `commands`: nothing of a lane
/// without a recording.
pub(crate) fn source(commands: &Commands, captures: &Captures, track: TrackId) -> ExportSource {
    let store = captures.store();
    let first = sw_jobs::runs_over(store, track).into_iter().next();
    let first = first.map(|run| TrackRef { run, track });
    ExportSource {
        name: crate::names::lane_name(captures, track),
        whats: first.and_then(whats).unwrap_or_default(),
        channels: first.map(|first| sw_sound::channel_names(captures, (first.run, track))).unwrap_or_default(),
        is_sound: sw_jobs::spectrogram::sound_of(store, track).is_some(),
        sounds: sounds(captures, track),
        runs: runs(commands, captures, track),
    }
}

/// The lanes of `captures` that are a sound, with their names, but the lane of `track`.
fn sounds(captures: &Captures, track: TrackId) -> Vec<(TrackId, String)> {
    let store = captures.store();
    let others = store.all_layers().into_keys().filter(|other| *other != track);
    let sounds = others.filter(|other| sw_jobs::spectrogram::sound_of(store, *other).is_some());
    sounds.map(|other| (other, crate::names::lane_name(captures, other))).collect()
}

/// Every kind of data a file can hold of `track`; the formats say which of them the track has.
fn whats(track: TrackRef) -> Option<Vec<ExportWhatOwned>> {
    let settings = SpectrumSettings::default();
    let spectrum = SpectrumExportOwned {
        track,
        span: None,
        fft: settings.fft,
        window: SpectrumWindow::Hann,
        channels: MaxLen::default(),
    };
    Some(vec![
        ExportWhatOwned::Series(SeriesExportOwned { track, span: None, channels: MaxLen::default() }),
        ExportWhatOwned::Items(ItemsExport { track, span: None }),
        ExportWhatOwned::Frames(FramesExportOwned { tracks: MaxLen::new(vec![track]).ok()?, span: None }),
        ExportWhatOwned::Levels(LevelsExportOwned { tracks: MaxLen::new(vec![track]).ok()?, span: None }),
        ExportWhatOwned::Spectrum(spectrum),
        ExportWhatOwned::Spectrogram(SpectrogramExport { track, span: None }),
    ])
}

/// The runs that draw the lane of `track`, by their start, each over what it shows of it.
fn runs(commands: &Commands, captures: &Captures, track: TrackId) -> Vec<RunChoice> {
    let (from, to) = ALL_TIME;
    let shown = TickSpan::new(from, to).map(|all| sw_jobs::series::shown_over(captures, track, all));
    let mut runs: Vec<(RunId, TimeRange)> = Vec::new();
    for (run, part) in shown.and_then(Result::ok).unwrap_or_default() {
        // a run still written is on no part of the lane yet: from its start to now
        let part = if (part.start(), part.end()) == (from, to) {
            let end = commands.now();
            commands.run_start(run).filter(|start| *start < end).map(|start| TimeRange { start, end })
        } else {
            Some(range(part))
        };
        let Some(part) = part else { continue };
        match runs.iter_mut().find(|(known, _)| *known == run) {
            Some((_, span)) => *span = TimeRange { start: span.start.min(part.start), end: span.end.max(part.end) },
            None => runs.push((run, part)),
        }
    }
    runs.sort_by_key(|(_, span)| span.start);
    runs.into_iter().map(|(run, span)| RunChoice { name: commands.file_of(run), span }).collect()
}
