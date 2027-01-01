//! The XY view (TL-262): two series channels on one clock, of one run or two (TL-307), drawn against each other, the
//! first across and the second up, on eventfull's `XyView`. It draws the runs of the two lanes that the timeline's
//! selection covers, and those it was opened on until something is selected. It shares the cursor, the skim and the selection with the timeline through the view
//! context (module `linked`): a click on the path puts the cursor at that sample's time, and the timeline's cursor
//! shows on the path as a dot. Its Phosphor switch draws the path as a CRT's light instead of lines, in the colour of
//! the tube chosen beside it, over a grid. The look (module `xy_look`) is saved with the view, and commands change it.
//! While the run records, each frame reads and draws only the samples the path grew by. A long run is read over several
//! frames and up to a limit (`sw_field_views_ui`), and the view says so.

#[cfg(not(target_arch = "wasm32"))]
mod picture;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use picture::Path;

use crate::xy_axes::Axes;
use crate::xy_look::Look;
use eventfull_gpu::GpuLanes;
use eventfull_timeline::phosphor::BeamProvider;
use eventfull_timeline::xy::{XyCost, XyFrame, XyLayer, XyResponse, XyView};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::{RunId, SeriesChannel, TrackId, TrackPair, TrackRef};
use sw_capture::{Captures, Tick, TickSpan};
use sw_commands::{Commands, XyViewLink, XyWanted};
use sw_field_views_ui::{FieldPath, PairRead, Shows, XyFailure, pair_of, runs_of, samples_max};
use sw_jobs::xy::XY_VIEW;
use sw_linked_ui as kept;
use sw_linked_ui::linked::{self, Follow};
use sw_linked_ui::live::{self, Growth, RETRY_AFTER};
use sw_panels::{Home, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget};

/// What the XY view is called before it reads its pair.
pub(crate) const TITLE: &str = "XY view";
/// What a view without a pair says: why, and what to do.
const NO_PAIR: &str = "This XY view names no pair of series: it was opened without one, or saved by an earlier version, \
                       which named the pair in a form no longer read. Remove it and open a new one from a series lane's \
                       menu, Analyse › XY with.";

inventory::submit!(WidgetKind {
    kind: XY_VIEW,
    about: "Two series on one clock drawn against each other, linked to the timeline's cursor and selection",
    traits: &[],
    spawn: |source| Box::new(XyWidget { bound: PairBound::of(source), ..XyWidget::default() }),
});

/// The pair an XY view is bound to, as a layout saves it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct PairBound {
    x: Side,
    y: Side,
}

/// One side of a pair, as a layout saves it: its run, its track and its channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Side {
    record: [u8; 16],
    nonce: u64,
    track: u64,
    channel: u16,
}

impl Side {
    /// The channel.
    const fn channel(self) -> SeriesChannel {
        SeriesChannel {
            run: RunId { record: self.record, nonce: self.nonce },
            track: TrackId(self.track),
            channel: self.channel,
        }
    }
}

impl From<SeriesChannel> for Side {
    fn from(c: SeriesChannel) -> Self {
        Self {
            record: c.run.record,
            nonce: c.run.nonce,
            track: c.track.0,
            channel: c.channel,
        }
    }
}

impl PairBound {
    /// The pair `source` names; `None` for a track, a device or no source.
    // spirit-level: allow(near-duplicate-fns) `linked::Bound::of` takes a track and leaves a pair, this one the other way round
    fn of(source: Option<&WidgetSourceOwned>) -> Option<Self> {
        match source? {
            WidgetSourceOwned::Pair(pair) => Some(Self::from(*pair)),
            WidgetSourceOwned::Track(_) | WidgetSourceOwned::Device(_) | WidgetSourceOwned::Data(_) | WidgetSourceOwned::Unknown(_) => None,
        }
    }

    /// The pair.
    const fn pair(self) -> TrackPair {
        TrackPair { x: self.x.channel(), y: self.y.channel() }
    }
}

impl From<TrackPair> for PairBound {
    fn from(pair: TrackPair) -> Self {
        Self { x: pair.x.into(), y: pair.y.into() }
    }
}

/// The XY view widget: the pair it is bound to, in the runs the selection covers, drawn against each other.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct XyWidget {
    /// Settings: the pair, as the layout saves it; `None` too for one saved in a form no longer read.
    #[serde(deserialize_with = "sw_layouts::readable")]
    bound: Option<PairBound>,
    /// Settings: how it draws the path, as chosen on the view or by a command; `None` before it first draws, for
    /// [Look::DEMO] in the demo project and lines in any other.
    look: Option<Look>,
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the window it is in.
    #[serde(skip)]
    home: Home,
    /// Transient: the view, opened again when its project's store changes.
    #[serde(skip)]
    shown: Option<Shown>,
    /// Transient: the project it reads, whichever is in front.
    #[serde(skip)]
    follow: Follow,
    /// Transient: the span of the last selection it looked at.
    #[serde(skip)]
    looked: Option<TickSpan>,
    /// Transient: the pair in the runs the last selection covered; `None` before the first, for the runs it is bound to.
    #[serde(skip)]
    selected: Option<TrackPair>,
    /// Transient: where the commands leave what they want of its look.
    #[serde(skip)]
    link: Option<Arc<XyViewLink>>,
    /// Transient: the fields put on its axes, and the drops on them (TL-383).
    #[serde(skip)]
    axes: Axes,
    /// Transient: the session's commands, for its export windows and its axes.
    #[serde(skip)]
    api: Option<sw_panels::Api>,
    /// Transient: the export windows its menu opened (FILE-15).
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    exports: sw_export_ui::ExportWindows,
}

/// The read of a path.
enum Reading {
    /// Two channels.
    Pair(PairRead),
    /// A field on an axis.
    Fields(Box<FieldPath>),
}

impl Reading {
    /// Begins the path of what the axes show, `shows`: its read and its first step.
    fn begin(
        (commands, captures): (&Commands, &Captures),
        shows: &[Shows; 2],
        at: (bool, sw_settings::XySamplesMax),
    ) -> Result<(Self, XyLayer), XyFailure> {
        if let Some(pair) = pair_of(shows) {
            return PairRead::begin(captures, pair, at).map(|(read, layer)| (Self::Pair(read), layer));
        }
        FieldPath::begin((commands, captures), shows, at).map(|(read, layer)| (Self::Fields(Box::new(read)), layer))
    }

    fn moved(&self, captures: &Captures) -> bool {
        match self {
            Self::Pair(read) => read.moved(captures),
            Self::Fields(read) => read.moved(),
        }
    }

    fn read_on(
        &mut self,
        captures: &Captures,
        path: &mut eventfull_view::xy::XyPath,
        at: (bool, sw_settings::XySamplesMax),
    ) -> Result<(), XyFailure> {
        match self {
            Self::Pair(read) => read.read_on(captures, path, at),
            Self::Fields(read) => read.read_on(captures, path, at),
        }
    }

    /// How much of the path is read, 0 to 1; `None` once it is whole.
    fn done(&self) -> Option<f32> {
        match self {
            Self::Pair(read) => read.done(),
            Self::Fields(read) => read.done(),
        }
    }

    fn goes_on(&self) -> bool {
        match self {
            Self::Pair(read) => read.goes_on(),
            Self::Fields(read) => read.goes_on(),
        }
    }

    fn limit(&self) -> Option<String> {
        match self {
            Self::Pair(read) => read.limit(),
            Self::Fields(read) => read.limit(),
        }
    }
}

/// A view of its pair.
struct Shown {
    view: XyView,
    /// What draws the phosphor's light; `None` where the window draws without wgpu.
    lanes: Option<GpuLanes>,
    /// Wakes the window as the pair's runs grow.
    growth: Growth,
    /// The path's read, until it has the whole of a run that no longer records.
    reading: Option<Reading>,
    /// When it last read the path from its start, or failed to read it, in egui's seconds; `None` before the first read.
    begun_at: Option<f64>,
    /// Why the last read failed, until one goes through.
    failed: Option<XyFailure>,
    /// What the view did in the last frame.
    response: Option<XyResponse>,
}

impl XyWidget {
    /// An XY view of `pair`.
    pub fn on(pair: TrackPair) -> Self {
        Self { bound: Some(PairBound::from(pair)), ..Self::default() }
    }

    /// The path it draws, once read.
    pub fn path(&self) -> Option<&XyLayer> {
        self.shown.as_ref()?.view.path()
    }

    /// Where sample `i` of the path was drawn in the last frame.
    pub fn screen_of(&self, i: usize) -> Option<egui::Pos2> {
        let shown = self.shown.as_ref()?;
        let rect = shown.response.as_ref()?.response.rect;
        let frame = XyFrame { rect, transform: shown.view.transform()? };
        Some(frame.to_screen(shown.view.path()?.path.point(i)?))
    }

    /// Where the last frame drew the timeline's cursor, on the session's clock.
    pub fn cursor(&self) -> Option<Tick> {
        self.shown.as_ref()?.view.cursor()
    }

    /// Takes the pair in the runs that draw its lanes over the span selected, when that is a new one; what it showed of
    /// others goes. A selection of other lanes, or where a lane of the pair shows nothing, and a cleared one leave it as
    /// it is.
    fn look_at_selection(&mut self, ctx: &egui::Context, captures: &Captures, bound: TrackPair) {
        let shared = linked::view_context(ctx, captures.clock().key()).get().1;
        let ours = |tracks: &[TrackId]| tracks.contains(&bound.x.track) || tracks.contains(&bound.y.track);
        let span = shared
            .selection
            .range()
            .filter(|span| !span.is_instant() && shared.selection.tracks().is_none_or(ours));
        if span.is_none() || self.looked == span {
            return;
        }
        self.looked = span;
        // a timeline that does not read fails the path's read too, which says so
        let found = span.and_then(|span| sw_jobs::xy::pair_over(captures, bound, span).ok().flatten());
        if let Some(pair) = found
            && pair != self.selected.unwrap_or(bound)
        {
            (self.selected, self.shown) = (Some(pair), None);
        }
    }

    /// Takes what the commands want of its look, before it draws and in a tab behind too, so that a save has it. A view
    /// that found no project waits: its first look depends on that.
    fn take_wanted(&mut self) {
        let (Some(commands), Some(bound)) = (&self.commands, self.bound) else {
            return;
        };
        let link = self.link.get_or_insert_with(|| commands.xy_view(bound.pair()));
        if self.follow.missing().is_some() {
            return;
        }
        let wanted = link.take();
        if wanted != XyWanted::default() {
            let look = self.look.unwrap_or_else(|| first_look(&self.follow, commands));
            self.look = Some(look.with(wanted));
        }
    }

    /// Offers to remove the view, which cannot show its pair.
    fn remove_ui(&self, ui: &mut egui::Ui) {
        kept::remove_ui(ui, self, (XY_VIEW, self.source()));
    }

    /// What a layout names the view bound to.
    fn source(&self) -> Option<WidgetSourceOwned> {
        self.bound.map(|bound| WidgetSourceOwned::Pair(bound.pair()))
    }

    /// Whether the pair the view draws, `pair`, is still in the project of `captures`. One that is not is let go and
    /// read anew once it is back, and the selection is looked at again: it may cover another pair.
    fn holds(&mut self, ctx: &egui::Context, captures: &Captures, pair: TrackPair) -> bool {
        let tracks = [pair.x, pair.y].map(|side| TrackRef { run: side.run, track: side.track });
        self.follow.look_for(ctx, captures, &tracks);
        let is_held = self.follow.missing().is_none();
        if !is_held {
            (self.shown, self.looked) = (None, None);
        }
        is_held
    }

    /// What drawing the path took in the last frame.
    pub fn cost(&self) -> Option<XyCost> {
        Some(self.shown.as_ref()?.view.cost())
    }

    /// What the view says while it draws only the first samples of its run, as many as the setting
    /// `timeline.xy_samples_max` lets it.
    pub fn limit(&self) -> Option<String> {
        self.shown.as_ref()?.reading.as_ref()?.limit()
    }

    /// Why the path could not be read, if it could not.
    pub fn error(&self) -> Option<String> {
        let failed = self.shown.as_ref().and_then(|shown| shown.failed.as_ref());
        self.follow.error_or(failed.map(ToString::to_string))
    }
}

impl Shown {
    /// Reads the path of what `shows` says when it never did, a step a frame, and while its run records what the path grew by. A
    /// live path that could not be read is read from its start again after [RETRY_AFTER].
    fn read(&mut self, ctx: &egui::Context, (commands, captures): (&Commands, &Captures), shows: &[Shows; 2]) {
        let now = sw_across::time(ctx);
        let live = self.growth.follow(ctx, captures, &runs_of(captures, shows));
        if self.reading.as_ref().is_some_and(|reading| reading.moved(captures)) {
            (self.reading, self.begun_at) = (None, None);
        }
        let max = samples_max(ctx);
        let read = match (&mut self.reading, self.view.path_mut()) {
            (Some(reading), Some(path)) => reading.read_on(captures, path, (live, max)),
            _ => {
                let due = |at: f64| live && now - at >= Duration::from_millis(RETRY_AFTER.get()).as_secs_f64();
                if !self.begun_at.is_none_or(due) {
                    return;
                }
                Reading::begin((commands, captures), shows, (live, max)).map(|(reading, layer)| {
                    self.view.set_path(Some(layer));
                    self.reading = Some(reading);
                })
            }
        };
        self.failed = read.err();
        if live && self.failed.is_some() {
            live::retry(ctx);
        }
        self.tell_progress(ctx);
        if self.failed.is_some() || !(live || self.reading.as_ref().is_some_and(Reading::goes_on)) {
            (self.reading, self.begun_at) = (None, Some(now));
        }
    }

    /// Lets the view say how much of the path is read, and asks for the frame that reads on.
    fn tell_progress(&mut self, ctx: &egui::Context) {
        let done = self.reading.as_ref().and_then(Reading::done);
        self.view.set_reading(done);
        if done.is_some() {
            ctx.request_repaint();
        }
    }

    /// Draws the path as `look` says, and puts there what a person chose on the view.
    fn ui(&mut self, ui: &mut egui::Ui, look: &mut Look) {
        let theme = linked::lane_theme(ui);
        let rect = ui.available_rect_before_wrap();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let beams = self.lanes.as_mut().map(|lanes| lanes as &mut dyn BeamProvider);
        self.view.set_look((*look).into());
        let response = self.view.show(&mut child, rect, (&theme, beams), None);
        if let Some(chosen) = response.look_changed {
            *look = chosen.into();
        }
        self.response = Some(response);
        ui.advance_cursor_after_rect(rect);
    }
}

/// How a view that follows `follow` draws before anybody chose: the demo project's as its loop does.
fn first_look(follow: &Follow, commands: &Commands) -> Look {
    if follow.is_demo(commands) { Look::DEMO } else { Look::default() }
}

/// What draws lanes and a path's phosphor light with the GPU of `home`, the window of `ctx`; `None` where it draws without
/// wgpu.
pub(crate) fn gpu_lanes(ctx: &egui::Context, home: &Home) -> Option<GpuLanes> {
    home.render_state().and_then(|rs| GpuLanes::new(ctx, Some(&rs)).ok())
}

/// Whether `widget` is an XY view of a pair of tracks.
pub fn is_xy(widget: &dyn Widget) -> bool {
    widget.typetag_name() == "XyWidget"
}

#[typetag::serde]
impl Widget for XyWidget {
    // spirit-level: allow(near-duplicate-fns) the entry point of a trait: a widget asks the app for what it shares
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.home = Home::of(cx);
        self.follow.init(cx, &self.home);
        self.logic(cx);
        self.api = sw_panels::api(cx, &self.home);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
        if let Some(shown) = &mut self.shown {
            shown.lanes = gpu_lanes(ctx, &self.home);
        }
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> egui::WidgetText {
        match self.path() {
            Some(layer) => format!("XY: {}", layer.name).into(),
            None => TITLE.into(),
        }
    }

    /// Follows its project from the start and before every frame, also in a tab behind: its tile has its owner undrawn.
    fn logic(&mut self, _cx: &Context) {
        let mut same = Some(());
        self.follow.look(self.commands.as_ref(), self.bound.map(|bound| bound.pair().x.run), &mut same);
        if same.is_none() {
            (self.shown, self.looked, self.selected) = (None, None, None);
        }
        self.take_wanted();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let Some(bound) = self.bound else {
            ve_theme::props::notice(ui, Tone::Crit, NO_PAIR);
            self.remove_ui(ui);
            return;
        };
        let Some(commands) = self.commands.clone() else {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this XY view no command API.");
            return;
        };
        let captures = self.follow.captures(&commands);
        let drawing = linked::draws(ui.ctx(), captures.clock().key());
        self.look_at_selection(ui.ctx(), &captures, bound.pair());
        let pair = self.selected.unwrap_or_else(|| bound.pair());
        if !self.holds(ui.ctx(), &captures, pair)
            && let Some(missing) = self.follow.missing()
        {
            kept::missing_ui(ui, self, missing, (XY_VIEW, self.source()));
            drawing.end(ui.ctx());
            return;
        }
        if self.axes.look((&commands, &captures), bound.pair(), pair) {
            self.shown = None;
        }
        self.axes.head(ui, self.api.as_ref(), &captures);
        let shown = self.shown.get_or_insert_with(|| {
            let clock = captures.clock();
            Shown {
                view: XyView::new(&linked::view_context(ui.ctx(), clock.key()), clock),
                lanes: gpu_lanes(ui.ctx(), &self.home),
                growth: Growth::default(),
                reading: None,
                begun_at: None,
                failed: None,
                response: None,
            }
        });
        shown.read(ui.ctx(), (&commands, &captures), &self.axes.shows(pair));
        if let Some(failed) = &shown.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The path could not be read: {failed}"));
            self.remove_ui(ui);
        }
        if let Some(limit) = self.limit() {
            ve_theme::props::notice(ui, Tone::Warn, limit);
        }
        if let Some(shown) = &mut self.shown {
            let look = self.look.get_or_insert_with(|| first_look(&self.follow, &commands));
            shown.ui(ui, look);
            let room = shown.response.as_ref().map(|response| response.response.rect);
            let name = shown.view.path().map_or(TITLE, |layer| layer.name.as_str());
            self.axes.drops(ui, (self.api.as_ref(), commands.focused()), (room, name));
            #[cfg(not(target_arch = "wasm32"))]
            picture::tell_look(ui.ctx(), bound.pair(), *look);
            #[cfg(not(target_arch = "wasm32"))]
            self.export(ui.ctx(), (&commands, &captures), pair);
        }
        drawing.end(ui.ctx());
    }

    fn owner(&self) -> Option<Owner> {
        self.follow.owner(self.commands.as_ref()?)
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            led: self.error().map(|error| (Status::Crit, error)),
            about: "Two series on one clock drawn against each other, a point per sample, of the runs the timeline's selection covers. A click on the path puts the cursor at that sample's time; the timeline's cursor shows on the path. Phosphor draws it as a CRT would: bright where it is slow or crosses itself. The menus beside it choose the tube whose colour it glows in, the screen it is drawn on and the grid under it. A right-click offers its export: a picture of the view, or the data of the two series.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
