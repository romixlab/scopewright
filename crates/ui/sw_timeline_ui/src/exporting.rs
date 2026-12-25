//! The export window of a view, with the picture it draws of itself, and "Export…" in a lane's menu, which offers all a
//! file can hold of the lane (FILE-15).

use crate::linked;
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use eventfull_view::ViewState;
use std::sync::Arc;
use sw_api::sw_session_api::{
    ExportWhatOwned, FramesExportOwned, ItemsExport, LevelsExportOwned, SeriesExportOwned, SpectrogramExport, SpectrumExportOwned,
    SpectrumWindow,
};
use sw_api_types::ww_si::Nanos;
use sw_api_types::{RunId, SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::{Captures, Tick, TickSpan};
use sw_commands::Commands;
use sw_export_ui::{DrawsPicture, ExportRequest, ExportSource, ExportWindow, RunChoice, ViewSpans};
use sw_panels::{Api, Home};
use sw_sound::SpectrumSettings;
use ww_api::prelude::MaxLen;

/// Most exports followed at once: past it the oldest goes on without a notice at its end.
const FOLLOWED_MAX: usize = 8;
/// The id of the entry in a lane's menu.
const ENTRY: &str = "export";
/// The whole of a session's clock, short of its ends so that a track's own clock can be moved on it.
const ALL_TIME: (Tick, Tick) = (Tick(i64::MIN / 4), Tick(i64::MAX / 4));

/// An export window with the copy of the view it draws.
type Open = (ExportWindow, Box<dyn DrawsPicture>);

/// Transient: the export windows of a view, the one open last and those whose jobs go on unseen.
#[derive(Default)]
pub(crate) struct Windows(Vec<Open>);

impl Windows {
    /// Opens the window that asks how `request` is exported; `view` draws its pictures.
    pub(crate) fn open(&mut self, request: ExportRequest, view: Box<dyn DrawsPicture>) {
        let Some(window) = ExportWindow::new(request) else { return };
        if self.0.len() == FOLLOWED_MAX {
            self.0.remove(0);
        }
        self.0.push((window, view));
    }

    /// Shows the open one in the OS window of `ctx`, which `home` is, and follows the others.
    pub(crate) fn show(&mut self, ctx: &egui::Context, (api, home): (&Api, &Home)) {
        if self.0.is_empty() {
            return;
        }
        let state = home.render_state();
        self.0.retain_mut(|(window, view)| window.show(ctx, (api, state.as_ref()), view.as_mut()));
    }
}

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

/// Whether the entry `chosen` in a lane's menu is "Export…".
pub(crate) fn is_chosen(chosen: &LaneActionChosen) -> bool {
    chosen.id == ENTRY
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
        Some("The lane is of a compared project: open that project to export its data")
    } else if source.whats.is_empty() {
        Some("The lane holds no recording yet")
    } else {
        None
    };
    ExportRequest {
        sources: vec![source],
        picture,
        first: sw_export_ui::First::Track,
        spans: spans_of(view),
        no_data: no_data.map(str::to_owned),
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
        runs: runs(commands, captures, track),
    }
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
