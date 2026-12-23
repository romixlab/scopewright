//! The start page's demo loop (PLAT-56): while the session holds no track, the timeline shows the loop's scene from a
//! store of its own, the start card under its lane. A click, key, scroll or file pauses it where it is; the
//! transport's play goes on from there, and its Stop puts the loop back to its start, Play then playing it from there.
//! A minimized window holds it too. While it plays, the session's head says [`sw_demo::NAME`] and the start card
//! [`DEMO_TITLE`](crate::DEMO_TITLE). [end_demo] ends it for the rest of the run. A scene that draws two series
//! against each other gets an XY tile right of the timeline, beside its lanes (PLAT-59).

use crate::drawn::{CLOCK_NAME, view_on};
use crate::facts::Facts;
use crate::lane_folds::LaneFolds;
use crate::transport::{self, Ask, NOTHING_TO_PLAY, State};
use crate::xy::PairRead;
use crate::{app_bar, hints};
use eventfull_gpu::GpuLanes;
use eventfull_timeline::active::TimelineId;
use eventfull_timeline::surface::{Body, SurfaceProvider};
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::{Frame, Timeline};
use eventfull_timeline::window::bar::BarAsk;
use eventfull_timeline::window::transport::TransportAsk;
use eventfull_timeline::xy::{XyCost, XyView};
use eventfull_view::arrange::NarrowRuler;
use eventfull_view::heatmap::AxisDirection;
use eventfull_view::series::{RangeRule, SeriesLane, ValueBounds};
use eventfull_view::xy::{Bounds, XyTransform, YAxis};
use eventfull_view::{LayoutOwned, Orientation, PlaySource, Selection, Speed, ViewContext, ViewState};
use std::sync::Arc;
use std::time::Duration;
use sw_api_types::ww_si::{Micros, Secs};
use sw_api_types::{SeriesChannel, SessionId, TrackPair};
use sw_capture::{Captures, Tick, TickSpan};
use sw_demo::{Camera, Director, Lane, LaneKind, XyPair};
use sw_jobs::heads::Head;
use ve_theme::Tokens;
use ve_widget::context::Context;

/// The bits scene's lane across the time axis: its 8 bit rows and a margin, so the start card has the room under it.
const BITS_PX: u16 = 136;

/// The sound scene's sound lane across the time axis.
const SOUND_PX: u16 = 56;

/// The sound scene's heat-map lane across the time axis: the word's letters in the spectrogram.
const SPECTROGRAM_PX: u16 = 128;

/// The value range the lane's axis stands at from its first sample to its last: a sound's full scale, a filtered PWM
/// output's whole duty. None leaves the lane its own fit.
fn value_range(kind: LaneKind) -> Option<ValueBounds> {
    match kind {
        LaneKind::Sound => ValueBounds::new(-1.0, 1.0),
        LaneKind::Filtered => ValueBounds::new(0.0, 1.0),
        _ => None,
    }
}

/// The PWM scene's bit lanes across the time axis.
const PWM_PX: u16 = 28;

/// The PWM scene's filtered outputs across the time axis.
const FILTERED_PX: u16 = 48;

/// The CAN scene's frame lane across the time axis: one dense band.
const CAN_LANE_PX: u16 = 32;

/// The CAN scene's filter lanes across the time axis: 8 of them stack the word's rows.
const FILTER_LANE_PX: u16 = 22;

/// The CAN scene's heat map across the time axis: 32 identifier rows, 5 px each.
const HEAT_MAP_PX: u16 = 160;

/// The share of the width the XY tile takes, right of the timeline, while a scene draws two series against each other.
const XY_SHARE: f32 = 0.45;

/// The lane headers' width in a timeline of [HEAD_FROM_PX] or wider: the longest name, "Sound spectrogram", is whole
/// beside its scale.
const HEAD_PX: u16 = 216;
/// The narrowest timeline that gives its lane headers [HEAD_PX]; a narrower one keeps eventfull's own width.
const HEAD_FROM_PX: f32 = 720.0;

/// The width the timeline keeps beside the XY tile: the lane headers and the start card at its full width.
const TIMELINE_MIN_PX: f32 = 580.0;

/// The scene time the view shows while it follows the recording.
const FOLLOW_SPAN: Secs<u32> = Secs::new(3);

/// Where the newest time stands across the view while it follows the recording, a share of its width from the left.
const FOLLOW_PLACE: f64 = 0.8;

/// Why stop, rewind and loop are off while the loop rests between two scenes.
const BETWEEN_SCENES: &str = "the demo rests between two scenes";

/// Where the window's leave to play the loop is kept, in egui's memory.
fn allowed_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::demo_allowed")
}

/// Where the end of the loop for the run is kept, in egui's memory.
fn ended_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::demo_ended")
}

/// Where whether the loop plays over session `id` is kept, in egui's memory.
fn over_id(id: SessionId) -> egui::Id {
    egui::Id::new("sw_timeline_ui::demo_over").with(id.0)
}

/// Lets the timelines of `ctx` play the start page's demo loop while their session holds no track (`on`), or not.
/// Until it is called they do not; the window calls it each frame from the setting `start.demo_loop`.
pub fn allow_demo(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(allowed_id(), on));
}

/// Ends the start page's demo loop in the timelines of `ctx` for the rest of the run, whatever [allow_demo] says
/// after: New project and Close call it. The setting stays, so the next start plays the loop again.
pub fn end_demo(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(ended_id(), true));
}

/// Whether a timeline of `ctx` plays the demo loop over session `id`, at rest between scenes or paused included, as
/// it last drew: the session's tab is then named [`sw_demo::NAME`].
pub fn demo_plays_over(ctx: &egui::Context, id: SessionId) -> bool {
    allowed(ctx) && ctx.data(|d| d.get_temp::<bool>(over_id(id)) == Some(true))
}

/// Whether the loop may play: [allow_demo] lets it and [end_demo] did not end it.
fn allowed(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(allowed_id()) == Some(true) && d.get_temp::<bool>(ended_id()) != Some(true))
}

/// The session as the loop sees it in a frame.
pub(crate) struct Session {
    /// Its store holds no track.
    pub(crate) empty: bool,
    /// It records.
    pub(crate) records: bool,
    /// Its id, which [demo_plays_over] asks about.
    pub(crate) id: SessionId,
    /// What finds the API snapshots a track's items leave out: the CAN scene's filters and heat map read frames with it.
    pub(crate) snapshots: Option<&'static ww_snapshots::Resolver>,
    /// The panel's name among the timelines, which the scene's timeline takes.
    pub(crate) timeline: TimelineId,
}

/// Says whether a loop plays over session `id`, for [demo_plays_over].
pub(crate) fn says_over(ctx: &egui::Context, id: SessionId, plays: bool) {
    ctx.data_mut(|d| d.insert_temp(over_id(id), plays));
}

/// A session's demo loop: none until a frame finds the session empty and the loop allowed. The panel that draws it
/// keeps the [Scene], so another one goes on where this stands.
#[derive(Default)]
pub(crate) struct Loop {
    /// The loop, playing or paused.
    playing: Option<Playing>,
    /// Why the loop stopped by itself, when it failed: it does not start again over this session.
    failed: Option<String>,
}

impl Loop {
    /// Plays a frame of the loop in `ui` over `session`, `id` the panel's widget and `scene` what it drew last; whether
    /// it drew, so the panel draws the session only when it did not. `pointer` is the session's view, which maps the
    /// pointer to the session's time for a file dropped on the lanes. The loop takes `ask`, a click on the bottom bar's
    /// transport, while it plays.
    pub(crate) fn frame(
        &mut self,
        ui: &mut egui::Ui,
        (cx, id): (&Context, egui::Id),
        (session, ask): (&Session, &mut Option<Ask>),
        (scene, pointer): (&mut Scene, &ViewState),
    ) -> bool {
        self.start(ui.ctx(), session);
        self.take(ui.ctx(), ask);
        let Some(playing) = &mut self.playing else {
            scene.0 = None;
            return false;
        };
        match playing.frame(ui, (cx, id, session.timeline), (scene, pointer)) {
            Ok(drew) => drew,
            Err(error) => {
                self.failed = Some(format!("The demo loop stopped: {error}"));
                (self.playing, scene.0) = (None, None);
                ui.ctx().request_repaint();
                false
            }
        }
    }

    /// Keeps `ask`, a click on the bottom bar's transport, for the loop's next frame while it plays, and leaves it
    /// otherwise.
    pub(crate) fn take(&mut self, ctx: &egui::Context, ask: &mut Option<Ask>) {
        if let Some(playing) = &mut self.playing
            && let Some(ask) = ask.take()
        {
            playing.ask = Some(ask);
            ctx.request_repaint();
        }
    }

    /// Settles the loop this frame plays: begun while the loop is allowed, the session is idle and the loop never failed
    /// over it; ended once the session holds a track or records, the setting turned it off, or [end_demo] ended it.
    fn start(&mut self, ctx: &egui::Context, session: &Session) {
        let idle = session.empty && !session.records;
        if !(allowed(ctx) && idle) {
            self.playing = None;
        } else if self.playing.is_none() && self.failed.is_none() {
            self.playing = Some(Playing::new(session.snapshots));
        }
        says_over(ctx, session.id, self.playing.is_some());
    }

    /// Whether the loop plays, at rest or paused included.
    pub(crate) fn plays(&self) -> bool {
        self.playing.is_some()
    }

    /// Where the loop's transport stood at its last frame, for the bottom bar; none while it does not play.
    pub(crate) fn transport(&self) -> Option<State> {
        self.playing.as_ref().map(|playing| playing.state.clone())
    }

    /// Time into the loop, while it plays or is paused.
    pub(crate) fn at(&self) -> Option<Micros<u32>> {
        Some(self.playing.as_ref()?.director.at())
    }

    /// Where the newest time of `scene`, the loop's, stands across the view, a share of its width from the left; none at
    /// rest.
    pub(crate) fn place(&self, scene: &Scene) -> Option<f64> {
        let playing = self.playing.as_ref()?;
        let visible = scene.visible()?;
        let width = visible.end().0.checked_sub(visible.start().0).filter(|&w| w > 0)?;
        // Ticks of a few seconds' view: f64 holds them exactly.
        #[expect(clippy::cast_precision_loss, reason = "ticks of a view a few seconds wide")]
        Some((playing.director.now().0 - visible.start().0) as f64 / width as f64)
    }

    /// Why the loop stopped by itself, when it failed.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }
}

/// The loop's scene as a panel draws it; none at rest, when the panel draws the plain start page.
#[derive(Default)]
pub(crate) struct Scene(Option<Shown>);

impl Scene {
    /// Whether the scene drawn shows what its store holds, its reads done; none while no scene is drawn.
    pub(crate) fn settled(&self) -> Option<bool> {
        Some(self.0.as_ref()?.timeline.settled())
    }

    /// The points of the path the XY tile draws, while a scene shows it.
    pub(crate) fn xy_points(&self) -> Option<usize> {
        let tile = self.0.as_ref()?.tile.as_ref()?;
        Some(tile.view.path().map_or(0, |layer| layer.path.len()))
    }

    /// What drawing the XY tile took in the last frame, while a scene shows it.
    pub(crate) fn xy_cost(&self) -> Option<XyCost> {
        Some(self.0.as_ref()?.tile.as_ref()?.view.cost())
    }

    /// The lanes of `kind` as last drawn, those of them that hold a series; none while no scene shows one.
    pub(crate) fn series_lanes(&self, kind: LaneKind) -> impl Iterator<Item = &SeriesLane> {
        self.0.iter().flat_map(move |shown| {
            let of_kind = shown.lanes_sized.iter().filter(move |lane| lane.kind == kind);
            of_kind.filter_map(|lane| match shown.timeline.body(lane.track)? {
                Body::Series(lane) => Some(lane),
                _ => None,
            })
        })
    }

    /// The span the scene's view shows, on the scene's clock; none at rest.
    pub(crate) fn visible(&self) -> Option<TickSpan> {
        self.0.as_ref()?.view.visible().ok()
    }

    /// Whether the scene's playhead moves; none at rest.
    fn plays(&self) -> Option<bool> {
        self.0.as_ref().map(|shown| shown.view.transport().playing().is_some())
    }
}

/// The loop under way, playing or paused.
struct Playing {
    director: Director,
    /// What the scenes read items with, for the director a Stop begins again.
    snapshots: Option<&'static ww_snapshots::Resolver>,
    /// egui's time at the last frame.
    last: Option<Duration>,
    /// A Stop put the loop back to its start: the scene shows paused there until Play.
    held: bool,
    /// The scene was paused at the last frame: a panel that takes the loop over shows it paused too.
    paused: bool,
    /// Where its transport stood at the last frame.
    state: State,
    /// A click on the bottom bar's transport, for the next frame.
    ask: Option<Ask>,
}

impl Playing {
    /// The loop at its start, its scenes reading items with `snapshots`.
    fn new(snapshots: Option<&'static ww_snapshots::Resolver>) -> Self {
        Self {
            director: Director::new(snapshots),
            snapshots,
            last: None,
            held: false,
            paused: false,
            state: State::off(NOTHING_TO_PLAY),
            ask: None,
        }
    }

    /// Does what `ask`, a click on the bottom bar's transport, says: a `scene` drawn takes it through its timeline.
    fn answer(&mut self, ctx: &egui::Context, ask: Ask, scene: &mut Scene) -> Result<(), String> {
        let plays = self.plays(scene);
        let transport = match ask {
            Ask::Rewind => {
                self.restart(scene)?;
                self.held = !plays;
                ctx.request_repaint();
                return Ok(());
            }
            Ask::PlayPause => TransportAsk::PlayPause,
            Ask::Stop => TransportAsk::Stop,
            Ask::Loop => TransportAsk::Loop,
            Ask::Speed(speed) => TransportAsk::Speed(speed),
        };
        match &mut scene.0 {
            Some(shown) => shown.timeline.ask_bar(ctx, BarAsk { transport: Some(transport), ..BarAsk::default() }),
            None if ask == Ask::PlayPause => self.held = plays,
            None => {}
        }
        Ok(())
    }

    /// Whether the loop moves on: its `scene` plays, or at rest nothing holds it.
    fn plays(&self, scene: &Scene) -> bool {
        scene.plays().unwrap_or(!self.held && !self.paused)
    }

    /// Where its transport stands: the `scene`'s, and at rest between scenes play and pause alone.
    fn transport(&self, scene: &Scene) -> State {
        let Some(shown) = &scene.0 else {
            let mut state = State::off(BETWEEN_SCENES);
            state.off.play = None;
            state.playing = self.plays(scene).then_some(Speed::FORWARD);
            return state;
        };
        let mut state = State::of(&shown.view, TickSpan::new(Tick(0), self.director.run_end()), false);
        // the loop starts anew wherever it stands
        state.off.rewind = None;
        state
    }

    /// Moves the loop on and draws its `scene` in the timeline named `key`; whether it drew.
    fn frame(
        &mut self,
        ui: &mut egui::Ui,
        (cx, id, key): (&Context, egui::Id, TimelineId),
        (scene, pointer): (&mut Scene, &ViewState),
    ) -> Result<bool, String> {
        self.sync(ui.ctx(), cx, scene)?;
        if let Some(ask) = self.ask.take() {
            self.answer(ui.ctx(), ask, scene)?;
        }
        self.advance(ui.ctx(), scene)?;
        self.sync(ui.ctx(), cx, scene)?;
        let drew = self.draw(ui, (id, key), (scene, pointer))?;
        self.paused = scene.plays() == Some(false);
        self.state = self.transport(scene);
        Ok(drew)
    }

    /// Draws `scene`, the loop's now, in the timeline named `key`, and pauses it for the person's input; whether there
    /// was one.
    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        (id, key): (egui::Id, TimelineId),
        (scene, pointer): (&mut Scene, &ViewState),
    ) -> Result<bool, String> {
        let ctx = ui.ctx().clone();
        let Some(shown) = &mut scene.0 else { return Ok(false) };
        shown.timeline.set_id(key);
        let played = shown.view.transport().playing().is_some();
        let drawn = shown.show(ui, id, (&self.director, pointer))?;
        let playing = shown.view.transport().playing().is_some();
        if playing && !played {
            self.held = false;
        }
        if drawn.stopped {
            self.restart(scene)?;
            ctx.request_repaint();
        } else if playing && interrupted(&ctx, &drawn.exempt, playing != played) {
            shown.view.transport_mut().pause();
            ctx.request_repaint();
        }
        Ok(true)
    }

    /// Puts the loop back to its start, held there: the first scene shows paused at its start until Play.
    fn restart(&mut self, scene: &mut Scene) -> Result<(), String> {
        self.director = Director::new(self.snapshots);
        self.director.advance(Micros::new(0)).map_err(|e| e.to_string())?;
        scene.0 = None;
        (self.held, self.paused) = (true, false);
        Ok(())
    }

    /// Moves the loop on by the frame's time, while its `scene` plays and the window is not minimized. At rest it holds
    /// while a pointer button is down, so the next scene does not move the start card under a click.
    fn advance(&mut self, ctx: &egui::Context, scene: &Scene) -> Result<(), String> {
        // egui's time starts at 0 and never runs negative; a time that did would only hold the loop.
        let now = Duration::try_from_secs_f64(ctx.input(|i| i.time)).unwrap_or_default();
        let since = self.last.replace(now).map_or(Duration::ZERO, |last| now.saturating_sub(last));
        let resting = scene.0.is_none() && ctx.input(|i| i.pointer.any_down());
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        if !self.plays(scene) || resting || minimized {
            return Ok(());
        }
        // A gap past u32's micros, such as a sleep, moves the loop on by its most step all the same.
        let by = Micros::new(u32::try_from(since.as_micros()).unwrap_or(u32::MAX));
        self.director.advance(by).map_err(|e| e.to_string())?;
        ctx.request_repaint();
        Ok(())
    }

    /// Builds `scene` again when the director began another one or a panel took the loop over, and drops it at rest.
    fn sync(&mut self, ctx: &egui::Context, cx: &Context, scene: &mut Scene) -> Result<(), String> {
        let begun = self.director.begun();
        let Some(captures) = self.director.captures() else {
            scene.0 = None;
            return Ok(());
        };
        if scene.0.as_ref().is_none_or(|s| s.begun != begun) {
            scene.0 = Some(Shown::new((ctx, cx), captures, (begun, !self.held && !self.paused))?);
        }
        if let Some(shown) = &mut scene.0 {
            shown.size(self.director.lanes());
        }
        Ok(())
    }
}

/// A scene drawn: the timeline over its store, its view and its lanes.
struct Shown {
    /// The director's count of scenes when it was built.
    begun: u64,
    /// The scene's lanes, sized.
    lanes_sized: Vec<Lane>,
    timeline: Timeline,
    view: ViewState,
    layout: LayoutOwned,
    /// What the lanes' heads were given to say (TL-320).
    facts: Facts,
    /// How the lanes made from others were made, for their heads.
    made: Vec<Head>,
    /// The lane bodies' painter; none without a wgpu render state.
    lanes: Option<GpuLanes>,
    /// Whether the view stopped following the recording, to fit or show what the director says.
    fitted: bool,
    /// The span the view marks as the director said last.
    marked: Option<TickSpan>,
    /// The XY tile, while the scene draws two series against each other.
    tile: Option<Tile>,
}

/// What a frame of [Shown::show] did besides drawing.
struct Drawn {
    /// Where the transport's slots are, which a press does not pause the loop in.
    exempt: Vec<egui::Rect>,
    /// The transport's Stop put the playhead back where play began.
    stopped: bool,
}

/// The height of a lane of kind `kind`.
fn px_of(kind: LaneKind) -> u16 {
    match kind {
        LaneKind::Sound => SOUND_PX,
        LaneKind::Spectrogram => SPECTROGRAM_PX,
        LaneKind::Pwm => PWM_PX,
        LaneKind::Filtered => FILTERED_PX,
        LaneKind::Frames => CAN_LANE_PX,
        LaneKind::FilteredFrames => FILTER_LANE_PX,
        LaneKind::FramesPerId => HEAT_MAP_PX,
        _ => BITS_PX,
    }
}

impl Shown {
    /// The timeline over `captures` on the host's time and following it, the director's scene `begun`; playing when
    /// `plays`, else paused.
    fn new((ctx, cx): (&egui::Context, &Context), captures: &Captures, (begun, plays): (u64, bool)) -> Result<Self, String> {
        let mut view = view_on(captures.clock().clone(), FOLLOW_SPAN)?;
        view.transport_mut().set_source(PlaySource::Host);
        view.transport_mut().set_follow_place(FOLLOW_PLACE).map_err(|e| e.to_string())?;
        if plays {
            view.transport_mut().play(Speed::FORWARD);
        }
        view.set_following(true).map_err(|e| e.to_string())?;
        let timeline = Timeline::new(Arc::clone(captures.store()), ctx, &view);
        let lanes = sw_panels::render_state(cx).and_then(|rs| GpuLanes::new(ctx, Some(&rs)).ok());
        let mut layout = LayoutOwned::new("demo");
        LaneFolds::given(ctx).set(&mut layout);
        let describers = sw_panels::commands(cx).map(|commands| Arc::clone(commands.describers())).unwrap_or_default();
        Ok(Self {
            begun,
            lanes_sized: Vec::new(),
            timeline,
            view,
            layout,
            facts: Facts::new(describers),
            made: Vec::new(),
            lanes,
            fitted: false,
            marked: None,
            tile: None,
        })
    }

    /// Gives each of `lanes`, the scene's, its height, once a lane comes.
    fn size(&mut self, lanes: Vec<Lane>) {
        if lanes == self.lanes_sized {
            return;
        }
        for lane in &lanes {
            let def = self.layout.lane_mut(lane.track);
            def.set_size_px(Orientation::Horizontal, Some(px_of(lane.kind)));
            if lane.kind == LaneKind::FramesPerId && sw_demo::can_heat_map().low_end_on_top {
                def.fixed_axis = AxisDirection::Falling;
            }
            if let Some(range) = value_range(lane.kind) {
                def.range = RangeRule::Bounds(range);
            }
        }
        let made = lanes
            .iter()
            .filter_map(|lane| lane.kind.made().map(|(text, hover)| (lane.track, text, hover.to_owned())));
        self.made = made.map(|(track, text, hover)| Head { track, text, hover }).collect();
        self.lanes_sized = lanes;
    }

    /// Gives the heads the column that shows the scenes' names whole, where `rect` has the room and no width is set.
    fn widen_heads(&mut self, rect: egui::Rect) {
        let heads = &mut self.layout.arrangement.head_px;
        if heads.is_none() && rect.width() >= HEAD_FROM_PX {
            *heads = Some(HEAD_PX);
        }
    }

    /// Whether a stop took the cursor from `before` back to where play started.
    fn stopped_since(&self, before: Option<Tick>) -> bool {
        let cursor = self.view.cursor();
        self.view.transport().playing().is_none() && cursor != before && cursor == self.view.stop_to()
    }

    /// Draws the scene as `director` has it, and the start card under its lanes.
    fn show(&mut self, ui: &mut egui::Ui, id: egui::Id, (director, pointer): (&Director, &ViewState)) -> Result<Drawn, String> {
        let hosting = app_bar::Hosting::begin(ui.ctx(), id, &mut self.timeline);
        let theme = if ui.visuals().dark_mode { Theme::DARK } else { Theme::LIGHT };
        self.camera(director, &theme)?;
        let frame = Frame {
            title: sw_demo::NAME,
            clock_name: CLOCK_NAME,
            markers: &[],
            run: TickSpan::new(Tick(0), director.run_end()),
            narrow_ruler: NarrowRuler::AsSet,
        };
        let whole = ui.available_rect_before_wrap();
        let gap = Tokens::of_ui(ui).space.l;
        let xy = director.xy();
        let rect = if xy.is_some() { beside_tile(whole, gap) } else { whole };
        self.widen_heads(rect);
        let lanes = self.lanes.as_mut().map(|l| l as &mut dyn SurfaceProvider);
        let before = self.view.cursor();
        let shown = self.timeline.show_with(ui, rect, &theme, &mut self.view, &mut self.layout, &frame, lanes, None);
        hosting.end(ui.ctx(), self.timeline.bar_parts());
        let shown = shown.map_err(|e| e.to_string())?;
        if let Some(captures) = director.captures()
            && self.facts.give(&mut self.timeline, captures.store(), &self.made)
        {
            ui.ctx().request_repaint();
        }
        let stopped = shown.transport_changed && self.stopped_since(before);
        ui.advance_cursor_after_rect(whole);
        let own_bar = self.timeline.own_bar();
        let area = hints::lanes_rect(&theme, rect, (&self.layout, &frame), own_bar);
        hints::publish_pointer(ui.ctx(), self.timeline.id(), pointer, area, self.layout.arrangement.orientation);
        let bottoms = self
            .lanes_sized
            .iter()
            .filter_map(|lane| self.timeline.lane_rect(lane.track))
            .map(|rect| rect.bottom() + gap);
        let top = bottoms.reduce(f32::max).unwrap_or(area.top());
        self.tile(
            ui,
            (director, xy),
            egui::Rect::from_x_y_ranges(rect.right() + gap..=whole.right(), area.top()..=top - gap),
            &theme,
        )?;
        let card = egui::Rect::from_min_max(egui::pos2(area.left(), top.min(area.bottom())), area.max);
        hints::empty(ui, card, hints::DEMO_TITLE);
        let bar = own_bar.then(|| egui::Rect::from_min_max(egui::pos2(rect.left(), area.bottom()), rect.max));
        let exempt = bar.into_iter().chain(transport::slot(ui.ctx())).collect();
        Ok(Drawn { exempt, stopped })
    }

    /// Draws the XY tile in `rect` while `xy`, `director`'s pair, shows; drops it once the pair goes.
    fn tile(
        &mut self,
        ui: &mut egui::Ui,
        (director, xy): (&Director, Option<XyPair>),
        rect: egui::Rect,
        theme: &Theme,
    ) -> Result<(), String> {
        let (Some(pair), Some(captures)) = (xy, director.captures()) else {
            self.tile = None;
            return Ok(());
        };
        let tile = self.tile.get_or_insert_with(|| Tile::new(captures));
        tile.read(captures, pair)?;
        if rect.height() > 0.0 && rect.width() > 0.0 {
            tile.show(ui, rect, theme, pair);
        }
        Ok(())
    }

    /// Moves the view as `director`'s camera says: with the recording, then once to the whole word over `theme`'s
    /// glide, then to each span it shows; and marks what it marks. While it follows, the playhead stands at the
    /// recording's newest time, so Stop has where play began to go back to. Paused, the view is the person's to look
    /// around in.
    fn camera(&mut self, director: &Director, theme: &Theme) -> Result<(), String> {
        if self.view.transport().playing().is_none() {
            return Ok(());
        }
        let mark = director.mark();
        if mark != self.marked {
            self.marked = mark;
            self.view.select(mark.map_or_else(Selection::default, Selection::range_only));
        }
        let camera = director.camera();
        if camera != Camera::Follow && !self.fitted {
            self.fitted = true;
            // The playhead leaves with follow: the relative ruler then counts from the window's start, not from a
            // time off screen. Stop still goes back to where play began.
            self.view.set_cursor(None);
            self.view.set_following(false).map_err(|e| e.to_string())?;
            if let Camera::Fit(span) = camera {
                self.view.set_glide_length(theme.motion.glide);
                return self.view.fit(span).map_err(|e| e.to_string());
            }
        }
        match camera {
            Camera::Follow => self.view.drive(director.now()),
            Camera::Fit(_) => Ok(()),
            Camera::Show(span) => {
                // The camera eases each step itself: a fit that glided would begin again each frame and never arrive.
                self.view.set_glide_length(Duration::ZERO);
                self.view.fit(span)
            }
        }
        .map_err(|e| e.to_string())
    }
}

/// The timeline's part of `whole` with the XY tile `gap` to its right.
fn beside_tile(whole: egui::Rect, gap: f32) -> egui::Rect {
    let tile = (whole.width() * XY_SHARE).min(whole.width() - TIMELINE_MIN_PX - gap).max(0.0);
    whole.with_max_x(whole.right() - tile - gap)
}

/// The XY tile beside the timeline: two series of the scene drawn against each other, read on as they grow.
struct Tile {
    view: XyView,
    /// The path's read, while it grows.
    reading: Option<PairRead>,
    /// The last read came once the path stopped growing: it is whole and no read follows.
    whole: bool,
}

impl Tile {
    /// The tile over the store `captures`, on a view context of its own: nothing the person sees shares it.
    fn new(captures: &Captures) -> Self {
        Self {
            view: XyView::new(&ViewContext::new(captures.clock().key()), captures.clock()),
            reading: None,
            whole: false,
        }
    }

    /// Reads what the path of `pair` in `captures` grew by since the last frame, until it is whole.
    fn read(&mut self, captures: &Captures, pair: XyPair) -> Result<(), String> {
        if self.whole {
            return Ok(());
        }
        match (&mut self.reading, self.view.path_mut()) {
            (Some(reading), Some(path)) => reading.read_on(captures, path, pair.growing).map_err(|e| e.to_string())?,
            _ => {
                let channel = |track| SeriesChannel { run: pair.run, track, channel: 0 };
                let tracks = TrackPair { x: channel(pair.x), y: channel(pair.y) };
                let (reading, layer) = PairRead::begin(captures, tracks, pair.growing).map_err(|e| e.to_string())?;
                self.view.set_path(Some(layer));
                self.reading = Some(reading);
            }
        }
        if !pair.growing {
            (self.reading, self.whole) = (None, true);
        }
        Ok(())
    }

    /// Draws the path in `rect`, fitted to the box the whole of `pair`'s path takes, so the word grows in place.
    fn show(&mut self, ui: &mut egui::Ui, rect: egui::Rect, theme: &Theme, pair: XyPair) {
        let size = [f64::from(rect.width()), f64::from(rect.height())];
        if let Some(fit) = XyTransform::fit(Bounds::new(pair.min, pair.max), size, YAxis::Up) {
            self.view.set_transform(fit);
        }
        self.view.show(ui, rect, (theme, None), None);
    }
}

/// Whether a person's input of this frame pauses the loop: a press outside `exempt`, a key other than Space, a scroll
/// or zoom, a file dragged in, or a click through accessibility that did not play or pause the loop (`toggled`).
fn interrupted(ctx: &egui::Context, exempt: &[egui::Rect], toggled: bool) -> bool {
    ctx.input(|i| {
        let files = !i.raw.hovered_files.is_empty() || !i.raw.dropped_files.is_empty();
        files || i.events.iter().any(|event| stops(event, exempt) || (clicks(event) && !toggled))
    })
}

/// Whether `event` pauses the loop whatever it did: a press outside `exempt`, a key other than Space, a scroll or zoom,
/// a clipboard key.
fn stops(event: &egui::Event, exempt: &[egui::Rect]) -> bool {
    match event {
        egui::Event::PointerButton { pos, pressed: true, .. } => !exempt.iter().any(|slot| slot.contains(*pos)),
        egui::Event::Key { key, pressed: true, .. } => *key != egui::Key::Space,
        egui::Event::MouseWheel { .. } | egui::Event::Zoom(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) => true,
        _ => false,
    }
}

/// Whether `event` is a click through accessibility, such as a screen reader's or a test's.
fn clicks(event: &egui::Event) -> bool {
    matches!(event, egui::Event::AccessKitActionRequest(request) if request.action == egui::accesskit::Action::Click)
}
