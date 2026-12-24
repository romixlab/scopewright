//! The export windows of a view and the spans they offer, and "Export…" in a lane's menu, which offers what of the lane
//! a file can hold (FILE-15).

use crate::linked;
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use sw_api::sw_session_api::{ExportWhatOwned, FramesExportOwned, ItemsExport, LevelsExportOwned, SeriesExportOwned};
use sw_api_types::ww_si::Nanos;
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use sw_capture::{Captures, TickSpan};
use sw_export_ui::{ExportRequest, ExportWindow, SpanChoice};
use sw_panels::Api;
use ww_api::prelude::MaxLen;

/// Most exports followed at once: past it the oldest goes on without a notice at its end.
const FOLLOWED_MAX: usize = 8;
/// The id of the entry in a lane's menu.
const ENTRY: &str = "export";

/// Transient: the export windows of a view, the one open last and those whose jobs go on unseen.
#[derive(Default)]
pub(crate) struct Windows(Vec<ExportWindow>);

impl Windows {
    /// Opens the window that asks how `request` is exported.
    pub(crate) fn open(&mut self, request: ExportRequest) {
        if self.0.len() == FOLLOWED_MAX {
            self.0.remove(0);
        }
        self.0.push(ExportWindow::new(request));
    }

    /// Shows the open one and follows the others.
    pub(crate) fn show(&mut self, ctx: &egui::Context, api: &Api) {
        self.0.retain_mut(|window| window.show(ctx, api));
    }
}

/// `span` in session time: a tick of the session's clock is a nanosecond.
pub(crate) fn range(span: TickSpan) -> TimeRange {
    let time = |ticks: i64| SessionTime::new(Nanos::new(ticks));
    TimeRange { start: time(span.start().0), end: time(span.end().0) }
}

/// The spans an export of a view of `captures` can take: the one `selected`, all there is, and what the timeline shows;
/// the words of the first two say what they cover.
pub(crate) fn spans(
    ctx: &egui::Context,
    captures: &Captures,
    (selected, [selection, all]): (Option<TickSpan>, [&str; 2]),
) -> Vec<SpanChoice> {
    let window = linked::view_context(ctx, captures.clock().key()).get().1.window;
    let visible = window
        .ok_or_else(|| "No timeline shows a span yet".to_owned())
        .and_then(|window| window.visible(captures.clock()).map_err(|error| error.to_string()));
    let choice = |label, about: &str, span| SpanChoice { label, about: about.to_owned(), span };
    vec![
        choice(
            "Selection",
            selection,
            selected
                .map(|span| Some(range(span)))
                .ok_or_else(|| "Nothing is selected on the timeline".to_owned()),
        ),
        choice("All", all, Ok(None)),
        choice("Visible", "What the timeline shows now", visible.map(|span| Some(range(span)))),
    ]
}

/// The entries of `rest` in a lane's menu and after them "Export…".
pub(crate) fn offered_on_lane(rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest(lane);
        let compared = "The lane is of a compared project: open that project to export it";
        entries.push(LaneAction {
            id: ENTRY.to_owned(),
            label: "Export…".to_owned(),
            hover: "Writes the lane to a file for another program: asks what of it, the format, the span and where to".to_owned(),
            off: lane.project.map(|_| compared.to_owned()),
            ..LaneAction::default()
        });
        entries
    })
}

/// Whether the entry `chosen` in a lane's menu is "Export…".
pub(crate) fn is_chosen(chosen: &LaneActionChosen) -> bool {
    chosen.id == ENTRY
}

/// What the lane of the entry `chosen` offers to export of `captures`, over the span `selected` at first; `None` for a
/// lane without a recording.
pub(crate) fn of_lane(
    ctx: &egui::Context,
    captures: &Captures,
    (chosen, selected): (&LaneActionChosen, Option<TickSpan>),
) -> Option<ExportRequest> {
    let track = chosen.track.track;
    let run = sw_jobs::runs_over(captures.store(), track).into_iter().next()?;
    let track = TrackRef { run, track };
    let covered = ["The span selected on the timeline", "All of the lane"];
    // TODO(FILE-16): the names of a series' channels.
    Some(ExportRequest {
        whats: vec![
            ExportWhatOwned::Series(SeriesExportOwned { track, span: None, channels: MaxLen::default() }),
            ExportWhatOwned::Items(ItemsExport { track, span: None }),
            ExportWhatOwned::Frames(FramesExportOwned { tracks: MaxLen::new(vec![track]).ok()?, span: None }),
            ExportWhatOwned::Levels(LevelsExportOwned { tracks: MaxLen::new(vec![track]).ok()?, span: None }),
        ],
        spans: spans(ctx, captures, (selected, covered)),
        channels: Vec::new(),
    })
}
