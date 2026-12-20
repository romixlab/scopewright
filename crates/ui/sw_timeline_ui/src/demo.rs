//! The start page's demo loop (PLAT-56): while the session holds no track, the timeline shows the loop's scene from a
//! store of its own, the start card under its lane, until the first click, key, scroll or file. The transport's play
//! and pause hold the loop; a minimized window holds it too.

use crate::{CLOCK_NAME, app_bar, hints, view_on};
use eventfull_gpu::GpuLanes;
use eventfull_timeline::surface::SurfaceProvider;
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::{Frame, Timeline};
use eventfull_view::arrange::NarrowRuler;
use eventfull_view::{LayoutOwned, Orientation, PlaySource, Selection, Speed, ViewState};
use std::sync::Arc;
use std::time::Duration;
use sw_api_types::ww_si::{Micros, Secs};
use sw_capture::{Captures, Tick, TickSpan};
use sw_demo::{Camera, Director, Lane, LaneKind};
use ve_theme::Tokens;
use ve_widget::context::Context;

/// The bits scene's lane across the time axis: its 8 bit rows and a margin, so the start card has the room under it.
const BITS_PX: u16 = 136;

/// The sound scene's sound lane across the time axis.
const SOUND_PX: u16 = 56;

/// The sound scene's heat-map lane across the time axis: the word's letters in the spectrogram.
const SPECTROGRAM_PX: u16 = 128;

/// The scene time the view shows while it follows the recording.
const FOLLOW_SPAN: Secs<u32> = Secs::new(3);

/// Where the window's leave to play the loop is kept, in egui's memory.
fn allowed_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::demo_allowed")
}

/// Where a person's stop of the loop is kept for the rest of the run, in egui's memory.
fn stopped_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::demo_stopped")
}

/// Lets the timelines of `ctx` play the start page's demo loop while their session holds no track (`on`), or not.
/// Until it is called they do not; the window calls it each frame from the setting `start.demo_loop`.
pub fn allow_demo(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(allowed_id(), on));
}

/// The session as the loop sees it in a frame.
pub(crate) struct Session {
    /// Its store holds no track.
    pub(crate) empty: bool,
    /// It records.
    pub(crate) records: bool,
    /// The count of its stores: another one, a project opened, stops the loop.
    pub(crate) stores: u64,
    /// Its name, which heads the timeline.
    pub(crate) name: String,
}

/// The panel's demo loop: none until a frame finds the session empty and the loop allowed.
#[derive(Default)]
pub(crate) struct Demo {
    /// The loop, while it plays or holds still after an input stopped it.
    playing: Option<Playing>,
    /// Why the loop stopped by itself, when it failed.
    failed: Option<String>,
}

impl Demo {
    /// Plays a frame of the loop in `ui` over `session`, `id` the panel's widget; whether it drew, so the panel draws
    /// the session only when it did not. `pointer` is the session's view, which maps the pointer to the session's time
    /// for a file dropped on the lanes.
    pub(crate) fn frame(&mut self, ui: &mut egui::Ui, (cx, id): (&Context, egui::Id), session: &Session, pointer: &ViewState) -> bool {
        let ctx = ui.ctx().clone();
        let Some(playing) = self.start(&ctx, session) else { return false };
        let drew = playing.frame(ui, (cx, id), session, pointer);
        if playing.stopped && !ctx.input(|i| i.pointer.any_down()) {
            self.playing = None;
            ctx.request_repaint();
        }
        match drew {
            Ok(drew) => drew,
            Err(error) => {
                self.failed = Some(format!("The demo loop stopped: {error}"));
                self.playing = None;
                ctx.data_mut(|d| d.insert_temp(stopped_id(), true));
                false
            }
        }
    }

    /// The loop this frame plays, begun when the loop is allowed, the session is idle and nothing stopped it in this
    /// run.
    fn start(&mut self, ctx: &egui::Context, session: &Session) -> Option<&mut Playing> {
        let allowed = ctx.data(|d| d.get_temp::<bool>(allowed_id()) == Some(true));
        let idle = session.empty && !session.records;
        self.end_on(ctx, session, allowed);
        if self.playing.is_none() && allowed && idle && ctx.data(|d| d.get_temp::<bool>(stopped_id()).is_none()) {
            self.playing = Some(Playing::new(session.stores));
        }
        self.playing.as_mut()
    }

    /// Ends the loop as `session` moved on: a track, a recording or another store stops it for the run. The setting
    /// turned off, `allowed` false, only drops it.
    fn end_on(&mut self, ctx: &egui::Context, session: &Session, allowed: bool) {
        let Some(playing) = &self.playing else { return };
        let moved = !session.empty || session.records || playing.stores != session.stores;
        if moved {
            ctx.data_mut(|d| d.insert_temp(stopped_id(), true));
        }
        if moved || !allowed {
            self.playing = None;
        }
    }

    /// Whether the scene drawn shows what its store holds, its reads done; none while no scene is drawn.
    pub(crate) fn settled(&self) -> Option<bool> {
        Some(self.playing.as_ref()?.shown.as_ref()?.timeline.settled())
    }

    /// Time into the loop, while it plays or holds still after a stop.
    pub(crate) fn at(&self) -> Option<Micros<u32>> {
        Some(self.playing.as_ref()?.director.at())
    }

    /// Why the loop stopped by itself, when it failed.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }
}

/// The loop under way.
struct Playing {
    director: Director,
    /// The count of the session's stores when it began.
    stores: u64,
    /// egui's time at the last frame.
    last: Option<Duration>,
    /// An input stopped it: it holds still and goes once no pointer button is down, so the click lands where it was
    /// pressed.
    stopped: bool,
    /// The scene drawn; none at rest, when the panel draws the plain start page.
    shown: Option<Shown>,
}

impl Playing {
    /// The loop at its start, on the session's store count `stores`.
    fn new(stores: u64) -> Self {
        Self {
            director: Director::new(),
            stores,
            last: None,
            stopped: false,
            shown: None,
        }
    }

    /// Moves the loop on and draws its scene; whether it drew.
    fn frame(&mut self, ui: &mut egui::Ui, (cx, id): (&Context, egui::Id), session: &Session, pointer: &ViewState) -> Result<bool, String> {
        let ctx = ui.ctx().clone();
        self.advance(&ctx)?;
        self.sync(&ctx, cx)?;
        let Some(shown) = &mut self.shown else {
            // At rest the plain start page shows: any press stops the loop before it comes back.
            self.stop_on(&ctx, &[], false);
            return Ok(false);
        };
        let played = shown.view.transport().playing().is_some();
        let exempt = shown.show(ui, id, session, (&self.director, pointer))?;
        let toggled = shown.view.transport().playing().is_some() != played;
        self.stop_on(&ctx, &exempt, toggled);
        Ok(true)
    }

    /// Stops the loop for the rest of the run when an input of this frame asks it, `exempt` the transport's slots and
    /// `toggled` whether the frame played or paused it.
    fn stop_on(&mut self, ctx: &egui::Context, exempt: &[egui::Rect], toggled: bool) {
        if !self.stopped && interrupted(ctx, exempt, toggled) {
            self.stopped = true;
            ctx.data_mut(|d| d.insert_temp(stopped_id(), true));
        }
    }

    /// Moves the loop on by the frame's time, while it plays, is not stopped and the window is not minimized.
    fn advance(&mut self, ctx: &egui::Context) -> Result<(), String> {
        // egui's time starts at 0 and never runs negative; a time that did would only hold the loop.
        let now = Duration::try_from_secs_f64(ctx.input(|i| i.time)).unwrap_or_default();
        let since = self.last.replace(now).map_or(Duration::ZERO, |last| now.saturating_sub(last));
        let paused = self.shown.as_ref().is_some_and(|s| s.view.transport().playing().is_none());
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        if self.stopped || paused || minimized {
            return Ok(());
        }
        // A gap past u32's micros, such as a sleep, moves the loop on by its most step all the same.
        let by = Micros::new(u32::try_from(since.as_micros()).unwrap_or(u32::MAX));
        self.director.advance(by).map_err(|e| e.to_string())?;
        ctx.request_repaint();
        Ok(())
    }

    /// Builds the drawn scene again when the director began another one, and drops it at rest.
    fn sync(&mut self, ctx: &egui::Context, cx: &Context) -> Result<(), String> {
        let begun = self.director.begun();
        let Some(captures) = self.director.captures() else {
            self.shown = None;
            return Ok(());
        };
        if self.shown.as_ref().is_none_or(|s| s.begun != begun) {
            self.shown = Some(Shown::new((ctx, cx), captures, begun)?);
        }
        if let Some(shown) = &mut self.shown {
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
    /// The lane bodies' painter; none without a wgpu render state.
    lanes: Option<GpuLanes>,
    /// Whether the view stopped following the recording, to fit or show what the director says.
    fitted: bool,
    /// The span the view marks as the director said last.
    marked: Option<TickSpan>,
}

impl Shown {
    /// The timeline over `captures`, playing on the host's time and following it, the director's scene `begun`.
    fn new((ctx, cx): (&egui::Context, &Context), captures: &Captures, begun: u64) -> Result<Self, String> {
        let mut view = view_on(captures.clock().clone(), FOLLOW_SPAN)?;
        view.transport_mut().set_source(PlaySource::Host);
        view.transport_mut().play(Speed::FORWARD);
        view.set_following(true).map_err(|e| e.to_string())?;
        let timeline = Timeline::new(Arc::clone(captures.store()), ctx, &view);
        let lanes = sw_panels::render_state(cx).and_then(|rs| GpuLanes::new(ctx, Some(&rs)).ok());
        Ok(Self {
            begun,
            lanes_sized: Vec::new(),
            timeline,
            view,
            layout: LayoutOwned::new("demo"),
            lanes,
            fitted: false,
            marked: None,
        })
    }

    /// Gives each of `lanes`, the scene's, its height, once a lane comes.
    fn size(&mut self, lanes: Vec<Lane>) {
        if lanes == self.lanes_sized {
            return;
        }
        for lane in &lanes {
            let px = match lane.kind {
                LaneKind::Sound => SOUND_PX,
                LaneKind::Spectrogram => SPECTROGRAM_PX,
                _ => BITS_PX,
            };
            self.layout.lane_mut(lane.track).set_size_px(Orientation::Horizontal, Some(px));
        }
        self.lanes_sized = lanes;
    }

    /// Draws the scene as `director` has it, and the start card under its lanes; where the transport's slots are, which
    /// a press does not stop the loop in.
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        id: egui::Id,
        session: &Session,
        (director, pointer): (&Director, &ViewState),
    ) -> Result<Vec<egui::Rect>, String> {
        let (hosting, ask) = app_bar::Hosting::start(ui.ctx(), id);
        self.timeline.set_own_bar(!hosting.hosted());
        if let Some(ask) = ask {
            self.timeline.ask_bar(ui.ctx(), ask);
        }
        let theme = if ui.visuals().dark_mode { Theme::DARK } else { Theme::LIGHT };
        self.camera(director, &theme)?;
        let frame = Frame {
            title: &session.name,
            clock_name: CLOCK_NAME,
            markers: &[],
            run: TickSpan::new(Tick(0), director.now()),
            narrow_ruler: NarrowRuler::AsSet,
        };
        let rect = ui.available_rect_before_wrap();
        let lanes = self.lanes.as_mut().map(|l| l as &mut dyn SurfaceProvider);
        let shown = self.timeline.show_with(ui, rect, &theme, &mut self.view, &mut self.layout, &frame, lanes, None);
        hosting.end(ui.ctx(), self.timeline.bar_parts());
        shown.map_err(|e| e.to_string())?;
        ui.advance_cursor_after_rect(rect);
        let own_bar = self.timeline.own_bar();
        let area = hints::lanes_rect(&theme, rect, (&self.layout, &frame), own_bar);
        hints::publish_pointer(ui.ctx(), pointer, area, self.layout.arrangement.orientation);
        let gap = Tokens::of_ui(ui).space.l;
        let bottoms = self
            .lanes_sized
            .iter()
            .filter_map(|lane| self.timeline.lane_rect(lane.track))
            .map(|rect| rect.bottom() + gap);
        let top = bottoms.reduce(f32::max).unwrap_or(area.top());
        hints::empty(ui, egui::Rect::from_min_max(egui::pos2(area.left(), top.min(area.bottom())), area.max));
        let bar = own_bar.then(|| egui::Rect::from_min_max(egui::pos2(rect.left(), area.bottom()), rect.max));
        Ok(bar.into_iter().chain(app_bar::transport_slot(ui.ctx())).collect())
    }

    /// Moves the view as `director`'s camera says: with the recording, then once to the whole word over `theme`'s
    /// glide, then to each span it shows; and marks what it marks.
    fn camera(&mut self, director: &Director, theme: &Theme) -> Result<(), String> {
        let mark = director.mark();
        if mark != self.marked {
            self.marked = mark;
            self.view.select(mark.map_or_else(Selection::default, Selection::range_only));
        }
        let camera = director.camera();
        if camera != Camera::Follow && !self.fitted {
            self.fitted = true;
            self.view.set_following(false).map_err(|e| e.to_string())?;
            if let Camera::Fit(span) = camera {
                return self.view.fit_gliding(span, theme.motion.glide).map_err(|e| e.to_string());
            }
        }
        match camera {
            Camera::Follow => self.view.follow_to(director.now()),
            Camera::Fit(_) => Ok(()),
            Camera::Show(span) => self.view.fit(span),
        }
        .map_err(|e| e.to_string())
    }
}

/// Whether a person's input of this frame stops the loop: a press outside `exempt`, a key other than Space, a scroll
/// or zoom, a file dragged in, or a click through accessibility that did not play or pause the loop (`toggled`).
fn interrupted(ctx: &egui::Context, exempt: &[egui::Rect], toggled: bool) -> bool {
    ctx.input(|i| {
        let files = !i.raw.hovered_files.is_empty() || !i.raw.dropped_files.is_empty();
        files || i.events.iter().any(|event| stops(event, exempt) || (clicks(event) && !toggled))
    })
}

/// Whether `event` stops the loop whatever it did: a press outside `exempt`, a key other than Space, a scroll or zoom,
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
