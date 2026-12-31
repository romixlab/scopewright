//! "Export…" in a lane's menu, which offers all a file can hold of the lane (FILE-15).

use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use eventfull_view::ViewState;
use sw_capture::Captures;
use sw_commands::Commands;
use sw_export_ui::{ExportRequest, FilmView, First, ViewSpans};
use sw_linked_ui::exporting::{range, source};
use sw_module_menus::{lane_export, span_export};

/// The id of the entry in a lane's menu.
const ENTRY: &str = "export";

/// The spans of the timeline drawn as `view`.
fn spans_of(view: &ViewState) -> ViewSpans {
    let selected = view.selection().range().filter(|span| !span.is_instant());
    ViewSpans {
        selection: selected.map(range).ok_or_else(|| "Nothing is selected on the timeline".to_owned()),
        about_selection: "The span selected on the timeline",
        visible: view.window().visible(view.clock()).map(range).map_err(|error| error.to_string()),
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
