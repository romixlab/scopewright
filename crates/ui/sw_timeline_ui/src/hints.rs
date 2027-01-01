//! The empty timeline: the real ruler, time axis and lane area, with the ways to start inside the lane area, and the
//! time under the pointer there for a file dropped on it (FILE-3). What a click here or in a lane's menu asks of the app
//! waits in egui's memory until the app takes it.

use crate::ways::Ways;
use egui::{RichText, TextStyle, TextWrapMode, WidgetText};
use eventfull_time::{Rounding, Tick};
use eventfull_timeline::active::{self, TimelineId};
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::Frame;
use eventfull_timeline::window;
use eventfull_view::Orientation;
use eventfull_view::arrange::{self, Input, LaneSize};
use eventfull_view::lanes::Lanes;
use eventfull_view::{LayoutOwned, ViewState, Viewport};
use sw_across::Across;
use sw_api_types::ww_si::Nanos;
use sw_api_types::{SessionId, SessionTime, SourceRefOwned};
use ve_theme::{EMPTY_STATE_WIDTH_MAX, EmptyAction, EmptyState, Tip, Tokens};

/// What the panel is headed while the session has no track.
pub const EMPTY_TITLE: &str = "No tracks yet";
/// What the panel is headed while the session has no track and the demo loop plays over it.
pub const DEMO_TITLE: &str = "Demo playing";
/// Id of the empty timeline's action that opens the Record panel.
pub(crate) const RECORD_INPUT: &str = "timeline.record_input";
/// Id of the empty timeline's action that opens the view of the connected device.
pub(crate) const OPEN_DEVICE: &str = "timeline.open_device";
/// Id of the empty timeline's action that connects a device.
pub(crate) const CONNECT: &str = "timeline.connect";
/// Id of the empty timeline's action that opens a project.
const OPEN_PROJECT: &str = "timeline.open_project";
/// Id of the empty timeline's action that imports a file.
const IMPORT_FILE: &str = "timeline.import_file";
/// Id of the empty timeline's action that starts the demo.
const DEMO: &str = "timeline.demo";
/// Id of the empty timeline's action that opens the robot demo.
const DEMO_ARM: &str = "timeline.demo_arm";

/// What a click on the empty timeline asks of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Open the Record panel, where an input is picked and recorded; nothing records yet (REC-20).
    Record,
    /// Show the view of the connected device.
    OpenDevice,
    /// Show the Devices page, where a device is connected.
    Connect,
    /// Ask for a project to open.
    OpenProject,
    /// Ask for files to import: sounds, tables, or both.
    ImportFile,
    /// Open the demo as an untitled project, each scene a tape (PLAT-60).
    Demo,
    /// Open the robot demo as an untitled project: a made arm whose elbow loses an encoder step (PLAT-87).
    DemoArm,
}

/// Where a click on the empty timeline waits for its timeline, in egui's memory of the frame: [tell_start] takes it in
/// the same one.
fn start_id() -> egui::Id {
    egui::Id::unique("sw_timeline_ui::start")
}

/// What a click on a timeline of a session asked, for the app, which may draw another window.
struct Clicked<T>(Option<(SessionId, T)>);

impl<T> Default for Clicked<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Send + 'static> Clicked<T> {
    /// Keeps `what` for the app, over what an earlier click asked.
    fn tell(ctx: &egui::Context, session: SessionId, what: T) {
        Across::of(ctx).change(|Self(clicked)| *clicked = Some((session, what)));
    }

    /// Takes what was asked in a session that `is_own`.
    fn take(ctx: &egui::Context, is_own: impl Fn(SessionId) -> bool) -> Option<T> {
        Across::of(ctx).show(ctx, |Self(clicked)| clicked.take_if(|(session, _)| is_own(*session)).map(|(_, what)| what))
    }
}

/// Gives the app the click on the start card of this frame, over the empty session `session`.
pub(crate) fn tell_start(ctx: &egui::Context, session: SessionId) {
    if let Some(start) = ctx.data_mut(|data| data.remove_temp::<Option<Start>>(start_id()).flatten()) {
        Clicked::tell(ctx, session, start);
    }
}

/// Where the time under the pointer is kept, in egui's memory: a position on screen, and what is dropped or drawn
/// there, belongs to the one window.
fn time_id() -> egui::Id {
    egui::Id::unique("sw_timeline_ui::time")
}

/// What a click on an empty timeline asked since the last call, in any window, over a session that `is_own`; the app
/// follows it.
pub fn take_start(ctx: &egui::Context, is_own: impl Fn(SessionId) -> bool) -> Option<Start> {
    Clicked::take(ctx, is_own)
}

/// Asks the window of `session` to open the Record panel at `input`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn ask_to_record(ctx: &egui::Context, session: SessionId, input: SourceRefOwned) {
    Clicked::tell(ctx, session, input);
}

/// The input whose Record panel a lane's menu asked for since the last call, in any window, in a session that `is_own`
/// (REC-20); the app opens the panel at it and records nothing.
pub fn take_record(ctx: &egui::Context, is_own: impl Fn(SessionId) -> bool) -> Option<SourceRefOwned> {
    Clicked::take(ctx, is_own)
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

/// Where the lanes and the ruler are in the timeline drawn in `rect` while it has no lane: the lanes take what the
/// arrangement leaves between the ruler, the heads and the edges, and the readout bar while the timeline shows its
/// `own_bar`.
pub(crate) fn lanes_and_ruler(
    theme: &Theme,
    rect: egui::Rect,
    (layout, frame): (&LayoutOwned, &Frame<'_>),
    own_bar: bool,
) -> [egui::Rect; 2] {
    let mut sizes = window::sizes(theme, layout.arrangement.orientation);
    if !own_bar {
        sizes.readout = 0.0;
    }
    let lanes = Lanes::default();
    let by_view = |_: &str, _: Option<u16>| no_lane((), None);
    let arranged = arrange::arrange(&Input {
        settings: layout.arrangement,
        ruler_style: layout.ruler_style,
        narrow_ruler: frame.narrow_ruler,
        size: [rect.width(), rect.height()],
        sizes: &sizes,
        lanes: &lanes,
        motion: None,
        lane: &|_, px| no_lane((), px),
        scroll: 0.0,
        markers: !frame.markers.is_empty(),
        view: &by_view,
        hidden: arrange::HiddenRoom::default(),
    });
    [arranged.lanes_area(), arranged.ruler]
        .map(|area| egui::Rect::from_min_max(rect.min + egui::vec2(area.x0, area.y0), rect.min + egui::vec2(area.x1, area.y1)))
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

/// What stands over the lanes of a session without a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Card {
    /// The ways to start, under this title.
    Start(&'static str),
    /// A line: another timeline of the session shows the ways to start.
    Elsewhere,
}

impl Card {
    /// Draws it over `area`, the lanes.
    pub(crate) fn show(self, ui: &mut egui::Ui, area: egui::Rect) {
        match self {
            Self::Start(title) => empty(ui, area, title),
            Self::Elsewhere => elsewhere(ui, area),
        }
    }
}

/// What an empty timeline says while another one of its session shows the ways to start.
pub const ELSEWHERE: &str = "The session's tracks show here too once there are some";

/// The line [ELSEWHERE] in the middle of `area`, wrapped to it; nothing where it has no room.
fn elsewhere(ui: &mut egui::Ui, area: egui::Rect) {
    let t = Tokens::of_ui(ui);
    let text = RichText::new(ELSEWHERE).font(t.type_scale.caption.font_id()).color(t.colors.text_muted);
    let galley = WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Wrap), area.width() - 2.0 * t.space.l, TextStyle::Body);
    let rect = egui::Align2::CENTER_CENTER.align_size_within_rect(galley.size(), area);
    if area.contains_rect(rect) {
        ui.put(rect, egui::Label::new(galley));
    }
}

/// What will show in the empty timeline, and how it gets there.
pub(crate) const TEXT: &str = "Record an input, such as a microphone or a power channel: its track shows here while it records, and so does \
                    each act on hardware. Or open a project, import a file, or drop one here: its track starts where you drop \
                    it.";

/// What Try the demo does.
const DEMO_HELP: &str = if cfg!(target_arch = "wasm32") {
    "Opens every scene of the demo as a new untitled project, each scene a tape. The pretend Portwright of the native app \
     is missing here: a browser page cannot run a device"
} else {
    "Opens every scene of the demo as a new untitled project, each scene a tape. A pretend Portwright comes with it to \
     try the device panels, with no hardware"
};

/// What Try the robot demo does.
const DEMO_ARM_HELP: &str = "Opens a small made robot arm as a new untitled project: its joints on the timeline, measured against \
     setpoint, and its model beside them. It opens where the encoder of the elbow loses a step; drag over the timeline to move the arm";

/// The ways to start: each action's id, its label and what a click does.
pub(crate) const ACTIONS: [(&str, &str, &str); 6] = [
    (
        RECORD_INPUT,
        "Record an input",
        "Opens the Record panel: every input with its level. Nothing records until you press Record there",
    ),
    (CONNECT, "Connect a device", "Shows the Devices page: pick a device the WireWeaver hub finds"),
    (OPEN_PROJECT, "Open a project", "Pick a project (.wwt) to open; Ctrl+O does the same"),
    (
        IMPORT_FILE,
        "Import a file",
        "Pick one file or many: a sound (WAV, FLAC, Ogg, Opus, MP3, M4A, AIFF, CAF, W64) becomes a track, a table (CSV and what a \
         reader takes) goes into the project's data",
    ),
    (DEMO, "Try the demo", DEMO_HELP),
    (DEMO_ARM, "Try the robot demo", DEMO_ARM_HELP),
];

/// How much of the start card the lanes have room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fit {
    /// The title, the text and the buttons one under the other.
    Whole,
    /// Without the text.
    NoText,
    /// The title over the buttons side by side, in as few lines as the lanes are wide for.
    Row,
    /// The title alone.
    Title,
    /// Not even the title.
    Nothing,
}

/// The sizes of the start card's parts, in points.
struct Parts {
    title: egui::Vec2,
    /// The text's height, wrapped to the card's width.
    text: f32,
    /// The size of each button on its own.
    buttons: Vec<egui::Vec2>,
    /// The height of a button in the stack.
    row: f32,
    gap: egui::Vec2,
}

impl Parts {
    /// Measures them for a card of `ways` as wide as `room`, headed `title`.
    fn of(ui: &egui::Ui, t: &Tokens, (title, room): (&str, f32), ways: &Ways) -> Self {
        let pad = ui.spacing().button_padding;
        let size =
            |text: RichText, wrap: f32| WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Wrap), wrap, TextStyle::Body).size();
        let wide = room.min(EMPTY_STATE_WIDTH_MAX);
        let button = |label: &str| {
            let text = WidgetText::from(label).into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, TextStyle::Button);
            let least = egui::vec2(0.0, ui.spacing().interact_size.y);
            (text.size() + 2.0 * pad).max(least)
        };
        let buttons: Vec<_> = ways.all.iter().map(|way| button(&way.label)).collect();
        Self {
            title: size(title_text(t, title), wide),
            text: size(RichText::new(&ways.text), wide).y,
            row: buttons.iter().map(|b| b.y).fold(t.chrome.row, f32::max),
            buttons,
            gap: ui.spacing().item_spacing,
        }
    }

    /// The buttons side by side in lines no wider than `width`, where that is wider than each of them.
    fn lines(&self, width: f32) -> Vec<&[egui::Vec2]> {
        let mut lines = Vec::new();
        let mut from = 0;
        for at in 1..=self.buttons.len() {
            let is_full = self.buttons.get(from..=at).is_none_or(|line| self.size_of(line).x > width);
            if is_full {
                lines.push(&self.buttons[from..at]);
                from = at;
            }
        }
        lines
    }

    /// The size of the buttons of `line` side by side.
    fn size_of(&self, line: &[egui::Vec2]) -> egui::Vec2 {
        let gaps = self.gap.x * (line.len() as f32 - 1.0);
        let height = line.iter().map(|b| b.y).fold(0.0, f32::max);
        egui::vec2(line.iter().map(|b| b.x).sum::<f32>() + gaps, height)
    }

    /// The size of the title over the buttons in [Self::lines] of `width`.
    fn row_card(&self, t: &Tokens, width: f32) -> egui::Vec2 {
        let lines = self.lines(width);
        let gaps = self.gap.y * (lines.len() as f32 - 1.0);
        let sizes = lines.iter().map(|line| self.size_of(line));
        let (wide, high) = sizes.fold((0.0_f32, 0.0), |(wide, high), size| (wide.max(size.x), high + size.y));
        egui::vec2(wide, self.title.y + t.space.s + high + gaps)
    }

    /// The most of the card that `area` has room for.
    fn fit(&self, t: &Tokens, area: egui::Vec2) -> Fit {
        let stacked = self.buttons.len() as f32 * (self.row + self.gap.y + t.space.m);
        // the stack starts a share down its room, so it fits only in more than its own height
        let bare = (area.y * TOP_SHARE).max(t.space.l) + self.title.y + self.gap.y + t.space.l + stacked;
        if bare + t.space.s + self.text + self.gap.y <= area.y {
            Fit::Whole
        } else if bare <= area.y {
            Fit::NoText
        } else if self.row_card(t, area.x).y <= area.y && self.row_card(t, area.x).x <= area.x {
            Fit::Row
        } else if self.title.y <= area.y && self.title.x <= area.x {
            Fit::Title
        } else {
            Fit::Nothing
        }
    }
}

/// How far down its room an [EmptyState] starts, as a share of its height.
const TOP_SHARE: f32 = 0.22;

/// The start card's title `title` in its font.
fn title_text(t: &Tokens, title: &str) -> RichText {
    RichText::new(title).font(t.type_scale.title.font_id()).color(t.colors.title)
}

/// What the lane area says while the session has no track: the ways to start, under `title`. With less height it
/// leaves out its text, then sets its buttons side by side, then keeps the title alone; it never leaves `area`.
pub(crate) fn empty(ui: &mut egui::Ui, area: egui::Rect, title: &str) {
    let t = Tokens::of_ui(ui);
    let ways = Ways::of(ui.ctx());
    let parts = Parts::of(ui, &t, (title, area.width()), &ways);
    let fit = parts.fit(&t, area.size());
    let clicked = ui
        .scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(area));
            match fit {
                Fit::Whole => stack(ui, EmptyState::new(title).text(ways.text.as_str()), &ways),
                Fit::NoText => stack(ui, EmptyState::new(title), &ways),
                Fit::Row => row(ui, &t, (title, area), (&parts, &ways)),
                Fit::Title => {
                    ui.put(area, egui::Label::new(title_text(&t, title)));
                    None
                }
                Fit::Nothing => None,
            }
        })
        .inner;
    if fit != Fit::Nothing {
        crate::stage::menu(ui, area);
    }
    let start = clicked.as_deref().and_then(start_of);
    if start.is_some() {
        ui.ctx().data_mut(|data| data.insert_temp(start_id(), start));
    }
}

/// What a click on the action `id` asks for.
fn start_of(id: &str) -> Option<Start> {
    match id {
        RECORD_INPUT => Some(Start::Record),
        OPEN_DEVICE => Some(Start::OpenDevice),
        CONNECT => Some(Start::Connect),
        OPEN_PROJECT => Some(Start::OpenProject),
        IMPORT_FILE => Some(Start::ImportFile),
        DEMO => Some(Start::Demo),
        DEMO_ARM => Some(Start::DemoArm),
        _ => None,
    }
}

/// Draws `card` with its buttons one under the other; the id of the one clicked.
fn stack(ui: &mut egui::Ui, card: EmptyState, ways: &Ways) -> Option<String> {
    let actions = ways.all.iter().map(|way| EmptyAction::new(way.id, way.label.as_str(), way.help.as_str()));
    actions.fold(card, EmptyState::action).show(ui).clicked
}

/// Draws the title over the buttons side by side, in the middle of `area`; the id of the one clicked.
fn row(ui: &mut egui::Ui, t: &Tokens, (title, area): (&str, egui::Rect), (parts, ways): (&Parts, &Ways)) -> Option<String> {
    let top = area.center().y - parts.row_card(t, area.width()).y / 2.0;
    let head = egui::Rect::from_center_size(egui::pos2(area.center().x, top + parts.title.y / 2.0), parts.title);
    ui.put(head, egui::Label::new(title_text(t, title)));
    let mut all = ways.all.iter();
    let mut y = head.bottom() + t.space.s;
    let mut clicked = None;
    for line in parts.lines(area.width()) {
        let whole = parts.size_of(line);
        let mut x = area.center().x - whole.x / 2.0;
        for (size, way) in line.iter().zip(all.by_ref()) {
            let button = ui.put(egui::Rect::from_min_size(egui::pos2(x, y), *size), egui::Button::new(way.label.as_str()));
            if Tip::new(way.label.as_str()).text(way.help.as_str()).show(button).clicked() {
                clicked = Some(way.id.to_owned());
            }
            x += size.x + parts.gap.x;
        }
        y += whole.y + parts.gap.y;
    }
    clicked
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{ACTIONS, RECORD_INPUT, ask_to_record, take_record};
    use sw_across::Across;
    use sw_api_types::{RoleOwned, SessionId, SourceRefOwned};
    use ww_api::prelude::MaxLen;

    #[test]
    fn recording_an_input_is_the_first_way_to_start() {
        assert_eq!(ACTIONS.first().map(|(id, label, _)| (*id, *label)), Some((RECORD_INPUT, "Record an input")));
    }

    #[test]
    fn an_input_asked_for_in_another_window_is_taken_once() {
        let input = SourceRefOwned {
            role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
            path: MaxLen::new("plug.current".to_owned()).expect("short"),
        };
        let ctx = egui::Context::default();
        let (across, tile) = (Across::default(), egui::Context::default());
        let _windows = [across.join(&ctx), across.join(&tile)];
        let session = SessionId(3);
        assert_eq!(take_record(&ctx, |_| true), None);
        ask_to_record(&tile, session, input.clone());
        assert_eq!(take_record(&ctx, |id| id != session), None, "it waits for the window of its session");
        assert_eq!(take_record(&ctx, |id| id == session), Some(input));
        assert_eq!(take_record(&ctx, |_| true), None);
    }
}
