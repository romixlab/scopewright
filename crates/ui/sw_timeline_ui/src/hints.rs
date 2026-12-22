//! The empty timeline: the real ruler, time axis and lane area, with the ways to start inside the lane area, and the
//! time under the pointer there for a file dropped on it (FILE-3).

use eventfull_time::{Rounding, Tick};
use eventfull_timeline::active::{self, TimelineId};
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::Frame;
use eventfull_timeline::window;
use eventfull_view::Orientation;
use eventfull_view::arrange::{self, Input, LaneSize};
use eventfull_view::lanes::Lanes;
use eventfull_view::{LayoutOwned, ViewState, Viewport};
use sw_api_types::SessionTime;
use sw_api_types::ww_si::Nanos;
use ve_theme::{EmptyAction, EmptyState};

/// What the panel is headed while the session has no track.
pub const EMPTY_TITLE: &str = "No tracks yet";
/// What the panel is headed while the session has no track and the demo loop plays over it.
pub const DEMO_TITLE: &str = "Demo playing";
/// Id of the empty timeline's action that connects a device.
const CONNECT: &str = "timeline.connect";
/// Id of the empty timeline's action that opens a project.
const OPEN_PROJECT: &str = "timeline.open_project";
/// Id of the empty timeline's action that imports a file.
const IMPORT_FILE: &str = "timeline.import_file";
/// Id of the empty timeline's action that starts the demo.
const DEMO: &str = "timeline.demo";

/// What a click on the empty timeline asks of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Show the Devices page, where a device is connected.
    Connect,
    /// Ask for a project to open.
    OpenProject,
    /// Ask for a file to import: a sound file.
    ImportAudio,
    /// Open the demo as an untitled project, each scene a tape (PLAT-60).
    Demo,
}

/// Where a click on the empty timeline waits for the app, in egui's memory of the frame.
fn start_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::start")
}

/// Where the time under the pointer is kept for the app, in egui's memory.
fn time_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::time")
}

/// What a click on an empty timeline asked since the last call; the app follows it.
pub fn take_start(ctx: &egui::Context) -> Option<Start> {
    ctx.data_mut(|data| data.remove_temp::<Option<Start>>(start_id()).flatten())
}

/// A timeline's lane area as last drawn, and the time along it.
#[derive(Clone, Copy)]
struct Mapped {
    timeline: TimelineId,
    /// The window that drew it, and the pass it did in.
    viewport: egui::ViewportId,
    pass: u64,
    /// Where the lanes are on screen.
    area: egui::Rect,
    /// Which way time runs.
    orientation: Orientation,
    /// The session time at the lanes' start edge, in nanoseconds.
    from: Tick,
    /// The session time at the lanes' end edge, in nanoseconds.
    to: Tick,
}

/// The timelines drawn in the window `ctx` draws, the last drawn last.
fn mapped(ctx: &egui::Context) -> Vec<Mapped> {
    let all = ctx.data(|data| data.get_temp::<Vec<Mapped>>(time_id())).unwrap_or_default();
    let viewport = ctx.viewport_id();
    all.into_iter().filter(|mapped| mapped.viewport == viewport).collect()
}

/// The session time at the start and end edge of the active timeline's lanes, of the one drawn last while the window
/// shows none; `None` when no timeline drew.
pub fn shown_span(ctx: &egui::Context) -> Option<(SessionTime, SessionTime)> {
    let (all, active) = (mapped(ctx), active::active(ctx));
    let mapped = all.iter().find(|mapped| Some(mapped.timeline) == active).or(all.last())?;
    Some((SessionTime::new(Nanos::new(mapped.from.0)), SessionTime::new(Nanos::new(mapped.to.0))))
}

/// The session time under `pos` on the lanes of the timeline there in the last frame; `None` when `pos` is over none, or
/// no timeline drew.
pub fn time_at(ctx: &egui::Context, pos: egui::Pos2) -> Option<SessionTime> {
    let pass = ctx.cumulative_pass_nr();
    let mapped = mapped(ctx).into_iter().rfind(|mapped| mapped.pass + 1 >= pass && mapped.area.contains(pos))?;
    let (along, len) = match mapped.orientation {
        Orientation::Horizontal => (pos.x - mapped.area.min.x, mapped.area.width()),
        Orientation::Vertical => (pos.y - mapped.area.min.y, mapped.area.height()),
    };
    if len <= 0.0 {
        return None;
    }
    // Linear between the two edges: exact while the axis folds no gap.
    let share = f64::from(along / len);
    let (Tick(from), Tick(to)) = (mapped.from, mapped.to);
    Some(SessionTime::new(Nanos::new(from + ((to - from) as f64 * share).round() as i64)))
}

/// A lane size nothing asks for: the empty arrangement has no lane.
fn no_lane<T>(_: T, _: Option<u16>) -> LaneSize {
    LaneSize { across: 0.0, tall_head: false, grows: false, default_across: 0.0 }
}

/// Where the lanes are in the timeline drawn in `rect` while it has none: what the arrangement leaves between the
/// ruler, the heads and the edges, and the readout bar while the timeline shows its `own_bar`.
pub(crate) fn lanes_rect(theme: &Theme, rect: egui::Rect, (layout, frame): (&LayoutOwned, &Frame<'_>), own_bar: bool) -> egui::Rect {
    let mut sizes = window::sizes(theme, layout.arrangement.orientation);
    if !own_bar {
        sizes.readout = 0.0;
    }
    let lanes = Lanes::default();
    let by_view = |_: &str, _: Option<u16>| no_lane((), None);
    let area = arrange::arrange(&Input {
        settings: layout.arrangement,
        ruler_style: layout.ruler_style,
        narrow_ruler: frame.narrow_ruler,
        size: [rect.width(), rect.height()],
        sizes: &sizes,
        lanes: &lanes,
        lane: &|_, px| no_lane((), px),
        scroll: 0.0,
        markers: !frame.markers.is_empty(),
        view: &by_view,
    })
    .lanes_area();
    egui::Rect::from_min_max(rect.min + egui::vec2(area.x0, area.y0), rect.min + egui::vec2(area.x1, area.y1))
}

/// Keeps the time at the edges of `area`, the lanes of `timeline`, for [time_at].
pub(crate) fn publish_pointer(ctx: &egui::Context, timeline: TimelineId, view: &ViewState, area: egui::Rect, orientation: Orientation) {
    let len = match orientation {
        Orientation::Horizontal => area.width(),
        Orientation::Vertical => area.height(),
    };
    let Some(vp) = Viewport::new(f64::from(len)) else { return };
    let edge = |along: f64| view.tick_at_px(along, vp, Rounding::NearestEven);
    if let (Ok(from), Ok(to)) = (edge(0.0), edge(f64::from(len))) {
        let (viewport, pass) = (ctx.viewport_id(), ctx.cumulative_pass_nr());
        let drawn = Mapped { timeline, viewport, pass, area, orientation, from, to };
        ctx.data_mut(|data| {
            let all = data.get_temp_mut_or_default::<Vec<Mapped>>(time_id());
            // one closed or moved to another window goes
            all.retain(|m| m.timeline != timeline && (m.viewport != viewport || m.pass + 1 >= pass));
            all.push(drawn);
        });
    }
}

/// What the lane area says while the session has no track: the ways to start, under `title`.
pub(crate) fn empty(ui: &mut egui::Ui, area: egui::Rect, title: &str) {
    let shown = ui
        .scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            EmptyState::new(title)
                .text(
                    "Connect a device, press Record in the bottom bar and tick its sources: its streams show here while \
                     they are recorded, and so does each act on hardware. Or open a project, import a file, or drop one \
                     here: its track starts where you drop it.",
                )
                .action(EmptyAction::new(
                    CONNECT,
                    "Connect a device",
                    "Shows the Devices page: pick a device the WireWeaver hub finds",
                ))
                .action(EmptyAction::new(
                    OPEN_PROJECT,
                    "Open a project",
                    "Pick a project (.wwt) to open; Ctrl+O does the same",
                ))
                .action(EmptyAction::new(
                    IMPORT_FILE,
                    "Import a file",
                    "Pick a sound file (WAV, FLAC) to add as a track; File, Import has the other importers",
                ))
                .action(EmptyAction::new(
                    DEMO,
                    "Try the demo",
                    "Opens every scene of the demo as a new untitled project, each scene a tape, with no hardware",
                ))
                .show(ui)
        })
        .inner;
    let start = match shown.clicked.as_deref() {
        Some(CONNECT) => Some(Start::Connect),
        Some(OPEN_PROJECT) => Some(Start::OpenProject),
        Some(IMPORT_FILE) => Some(Start::ImportAudio),
        Some(DEMO) => Some(Start::Demo),
        _ => None,
    };
    if start.is_some() {
        ui.ctx().data_mut(|data| data.insert_temp(start_id(), start));
    }
}
