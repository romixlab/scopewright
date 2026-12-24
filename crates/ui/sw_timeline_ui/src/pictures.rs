//! A view as a picture for a report or a bug (TL-61): the window that asks for it, and the copy of the view it draws.
//!
//! A copy is made as the window opens and shares nothing with the view on screen but the store: the view goes on, plays
//! or records, and the picture shows what the person saw. The window draws the copy in an egui context of its own.
//!
//! The view may move to another OS window meanwhile, which has a context and a thread of its own: so a copy keeps no
//! context of a window, and what it drew in is made anew where the context is another.

use crate::drawn::{CLOCK_NAME, Chosen, Drawn, Now, project_colours};
use crate::facts::Facts;
use crate::head::Heads;
use crate::linked::{lane_theme, view_context};
use crate::notes::lane_notes;
use crate::spectrum::times_words;
use eventfull_gpu::GpuLanes;
use eventfull_time::Clock;
use eventfull_timeline::phosphor::BeamProvider;
use eventfull_timeline::surface::SurfaceProvider;
use eventfull_timeline::theme;
use eventfull_timeline::widget::{Frame, LaneAction, LaneActions, Timeline};
use eventfull_timeline::xy::{XyLayer, XyView};
use eventfull_view::arrange::NarrowRuler;
use eventfull_view::comments::CommentView;
use eventfull_view::heatmap::LevelsShown;
use eventfull_view::status::LaneState;
use eventfull_view::xy::{XyLook, XyTransform};
use eventfull_view::{LayoutOwned, Selection, Shared, ViewContext, ViewState};
use std::sync::Arc;
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use sw_export_ui::{PictureFact, PictureRequest, PictureWindow, Readiness};
use sw_jobs::heads::Head;
use sw_panels::{Api, Home};
use ve_theme::menu::LinkButton;
use ve_widget::context::Context;

/// The id of the entry in a lane's menu.
const ENTRY: &str = "picture";
/// The passes after which the lanes of a running recording are taken as they are: its store never comes to rest.
const LIVE_PASSES: u32 = 300;

/// A copy of a view that draws itself off screen; it goes with its view to a window on another thread.
pub(crate) trait Drawing: Send {
    /// Draws the whole of `ui` and says whether it has loaded all it shows. The context of `ui` changes with each
    /// picture; `gpu` makes what draws through the GPU in it.
    fn draw(&mut self, ui: &mut egui::Ui, gpu: &dyn Fn() -> Option<GpuLanes>) -> Readiness;
}

/// Transient: the picture window of a view with the copy it draws. One at a time: it lies over the whole app.
#[derive(Default)]
pub(crate) struct Pictures {
    api: Option<Api>,
    /// The OS window the view is in, whose GPU draws the picture.
    home: Home,
    open: Option<(PictureWindow, Box<dyn Drawing>)>,
}

impl Pictures {
    /// Takes what the window needs from the widgets' context `cx`; `home` is the OS window of the view.
    pub(crate) fn init(&mut self, cx: &Context, home: &Home) {
        self.api = sw_panels::api(cx, home);
        self.home = home.clone();
    }

    /// Opens the window that asks how the picture of `view` is made.
    pub(crate) fn open(&mut self, request: PictureRequest, view: Box<dyn Drawing>) {
        self.open = Some((PictureWindow::new(request), view));
    }

    /// Shows the window, if one is open, in the OS window of `ctx`, where the view just drew.
    pub(crate) fn show(&mut self, ctx: &egui::Context) {
        let (Some((window, view)), Some(api)) = (&mut self.open, &self.api) else {
            return;
        };
        let state = self.home.render_state();
        let open = window.show(ctx, (api, state.as_ref()), &mut |ui, state| {
            let ctx = ui.ctx().clone();
            view.draw(ui, &|| GpuLanes::new(&ctx, Some(state)).ok())
        });
        if !open {
            self.open = None;
        }
    }

    /// Opens a picture of the timeline `drawn` in `ui` when that was `chosen` in a lane's menu, and shows the window;
    /// what else was chosen.
    pub(crate) fn frame(
        &mut self,
        ui: &egui::Ui,
        (commands, heads, now): (&Commands, &Heads, Now),
        drawn: &Drawn,
        mut chosen: Chosen,
    ) -> Chosen {
        if chosen.0.take_if(|entry| entry.id == ENTRY).is_some() {
            match Lanes::of(ui.ctx(), (commands, heads, now), drawn) {
                Ok(lanes) => {
                    let request = lanes.request(ui.max_rect().size());
                    self.open(request, Box::new(lanes));
                }
                Err(error) => sw_panels::notice::raise(ui.ctx(), "No picture", error),
            }
        }
        self.show(ui.ctx());
        chosen
    }
}

/// A line of where a picture is from.
pub(crate) fn fact(name: &str, value: impl Into<String>) -> PictureFact {
    PictureFact { name: name.to_owned(), value: value.into() }
}

/// The entries of `rest` in a lane's menu and after them "Picture of the timeline…".
pub(crate) fn offered_on_lane(rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest(lane);
        entries.push(LaneAction {
            id: ENTRY.to_owned(),
            label: "Picture of the timeline…".to_owned(),
            hover: "Writes the lanes as they show now to a PNG or SVG file: asks the size, the colours and where to".to_owned(),
            ..LaneAction::default()
        });
        entries
    })
}

/// The menu of the view drawn as `view`, which offers its picture; whether that was clicked. `off` says why there is
/// none.
pub(crate) fn menu(view: &egui::Response, off: Option<&str>) -> bool {
    let mut clicked = false;
    let about = "Writes the view as it shows now to a PNG or SVG file: asks the size, the colours and where to.";
    view.context_menu(|ui| {
        if ui.add(LinkButton::new("Picture…").tooltip(about).disabled_because(off)).clicked() {
            clicked = true;
            ui.close();
        }
    });
    clicked
}

/// The timeline as it stood when its picture was asked.
struct Lanes {
    commands: Commands,
    store: Arc<Store>,
    view: ViewState,
    layout: LayoutOwned,
    /// The project's name, which heads the window.
    name: String,
    run: Option<TickSpan>,
    /// Up to where the lanes mark the time after their last run.
    marks_to: Option<Tick>,
    /// How far the lanes are scrolled, in points.
    scroll: f32,
    levels: LevelsShown,
    /// What the heads of the result lanes say.
    texts: Vec<Head>,
    /// The lights the host gave the lanes on screen.
    states: Vec<(LaneTrack, LaneState)>,
    /// Whether the session recorded.
    live: bool,
    /// The timeline in the context it was last drawn in.
    built: Option<BuiltLanes>,
}

/// A timeline over the store of [Lanes], in one context.
struct BuiltLanes {
    ctx: egui::Context,
    timeline: Timeline,
    lanes: Option<GpuLanes>,
    view: ViewState,
    layout: LayoutOwned,
    facts: Facts,
    passes: u32,
}

impl Lanes {
    /// A copy of `drawn`, which `ctx` showed in the session of `commands` at `now` with `heads`.
    ///
    /// # Errors
    ///
    /// When the view cannot stand still.
    fn of(ctx: &egui::Context, (commands, heads, now): (&Commands, &Heads, Now), drawn: &Drawn) -> Result<Self, String> {
        let mut view = drawn.view.clone();
        // the copy moves no other view, and nothing moves it
        view.unlink();
        view.transport_mut().pause();
        view.set_following(false).map_err(|e| e.to_string())?;
        view.set_hover(None);
        view.set_skim(None);
        let state = |lane: &LaneTrack| Some((*lane, drawn.timeline.lane_light(*lane)?.1.top()?.clone()));
        Ok(Self {
            commands: commands.clone(),
            store: Arc::clone(drawn.captures.store()),
            view,
            layout: drawn.layout.clone(),
            name: drawn.name.clone(),
            run: drawn.run(now),
            marks_to: now.marks_to(),
            scroll: drawn.timeline.lane_scroll(),
            levels: crate::levels::given(ctx),
            texts: heads.texts.clone(),
            states: drawn.marked.iter().filter_map(state).collect(),
            live: now.records,
            built: None,
        })
    }

    /// What the window asks about, the view `points` large on screen.
    fn request(&self, points: egui::Vec2) -> PictureRequest {
        let mut facts = vec![fact("Project", self.name.as_str())];
        if let Ok(span) = self.view.window().visible(self.view.clock()) {
            facts.push(fact("Session time", times_words(span)));
        }
        PictureRequest { title: format!("{} timeline", self.name), facts, points }
    }

    /// The timeline in `ctx`, its bodies drawn by `lanes`.
    fn build(&self, ctx: &egui::Context, lanes: Option<GpuLanes>) -> BuiltLanes {
        let (view, store, commands) = (self.view.clone(), &self.store, &self.commands);
        let mut timeline = Timeline::new(Arc::clone(store), ctx, &view);
        timeline.set_decoders(Arc::new(commands.item_decoders()));
        timeline.set_lane_notes(Some(lane_notes(Arc::clone(store), commands.clone())));
        let named = commands.clone();
        timeline.set_run_names(Some(Box::new(move |run| named.file_of(run))));
        timeline.set_comments(Some(CommentView::new(view.clock().key())));
        timeline.set_levels_default(self.levels);
        timeline.set_own_bar(false);
        timeline.set_transport_bar(false);
        timeline.set_transport_keys(false);
        timeline.set_now(self.marks_to);
        timeline.set_lane_scroll(self.scroll);
        for (lane, state) in &self.states {
            timeline.set_lane_status(*lane, Some(state.clone()));
        }
        BuiltLanes {
            ctx: ctx.clone(),
            timeline,
            lanes,
            view,
            layout: self.layout.clone(),
            facts: Facts::new(Arc::clone(commands.describers())),
            passes: 0,
        }
    }
}

impl Drawing for Lanes {
    fn draw(&mut self, ui: &mut egui::Ui, gpu: &dyn Fn() -> Option<GpuLanes>) -> Readiness {
        if !theme::install_fonts(ui.ctx()) {
            return Readiness::Waiting;
        }
        if self.built.as_ref().is_none_or(|built| built.ctx != *ui.ctx()) {
            self.built = Some(self.build(ui.ctx(), gpu()));
        }
        let Some(built) = &mut self.built else { return Readiness::Waiting };
        built.passes = built.passes.saturating_add(1);
        built.timeline.set_project_colours(Some(project_colours(ui, &self.commands)));
        let frame = Frame {
            title: &self.name,
            clock_name: CLOCK_NAME,
            markers: &[],
            run: self.run,
            narrow_ruler: NarrowRuler::AsSet,
        };
        let (rect, theme) = (ui.available_rect_before_wrap(), lane_theme(ui));
        let lanes = built.lanes.as_mut().map(|lanes| lanes as &mut dyn SurfaceProvider);
        let shown = built.timeline.show_with(ui, rect, &theme, &mut built.view, &mut built.layout, &frame, lanes, None);
        // a lane's height and head are known once it was drawn: what they change shows in the next pass
        let moved = built.facts.give(&mut built.timeline, &self.store, &self.texts);
        let whole = built.timeline.settled() && !built.timeline.bins_pending();
        let taken = self.live && built.passes >= LIVE_PASSES;
        if shown.is_ok() && !moved && (whole || taken) {
            Readiness::Ready
        } else {
            Readiness::Waiting
        }
    }
}

/// An XY view as it stood when its picture was asked.
pub(crate) struct Path {
    clock: Clock,
    layer: XyLayer,
    look: XyLook,
    cursor: Option<Tick>,
    selection: Selection,
    /// The part shown, and the size it was shown at.
    part: Option<(XyTransform, egui::Vec2)>,
    /// The view in the context it was last drawn in.
    built: Option<(egui::Context, XyView, Option<GpuLanes>)>,
}

impl Path {
    /// A copy of `view`, which `ctx` showed `size` large on `clock`; `None` before it has a path.
    pub(crate) fn of(ctx: &egui::Context, clock: &Clock, (view, size): (&XyView, egui::Vec2)) -> Option<Self> {
        let shared = view_context(ctx, clock.key()).get().1;
        Some(Self {
            clock: clock.clone(),
            layer: view.path()?.clone(),
            look: view.look(),
            cursor: shared.cursor,
            selection: shared.selection,
            part: view.transform().map(|part| (part, size)),
            built: None,
        })
    }

    /// What the window asks about, the view being of the project `name` and `points` large on screen.
    pub(crate) fn request(&self, name: &str, points: egui::Vec2) -> PictureRequest {
        let mut facts = vec![fact("Project", name), fact("Series", self.layer.name.as_str())];
        let ticks = self.layer.path.ticks();
        let span = ticks.first().zip(ticks.last()).and_then(|(from, to)| TickSpan::new(Tick(*from), Tick(*to)));
        if let Some(span) = span {
            facts.push(fact("Session time", times_words(span)));
        }
        PictureRequest { title: format!("{} XY", self.layer.name), facts, points }
    }

    /// The view in a context of its own, the part shown scaled to `size`; `None` where its marks are not taken.
    fn build(&self, size: egui::Vec2) -> Option<XyView> {
        let own = ViewContext::new(self.clock.key());
        let marks = Shared {
            cursor: self.cursor,
            selection: self.selection.clone(),
            ..Shared::default()
        };
        own.update(|shared| *shared = marks).ok()?;
        let mut view = XyView::new(&own, &self.clock);
        view.set_controls(false);
        view.set_look(self.look);
        view.set_path(Some(self.layer.clone()));
        let part = self.part.and_then(|(part, was)| {
            let by = (size.x / was.x).min(size.y / was.y);
            XyTransform::new(part.center(), part.px_per_unit() * f64::from(by), part.y_axis())
        });
        if let Some(part) = part {
            view.set_transform(part);
        }
        Some(view)
    }
}

impl Drawing for Path {
    fn draw(&mut self, ui: &mut egui::Ui, gpu: &dyn Fn() -> Option<GpuLanes>) -> Readiness {
        if !theme::install_fonts(ui.ctx()) {
            return Readiness::Waiting;
        }
        let rect = ui.available_rect_before_wrap();
        if self.built.as_ref().is_none_or(|(ctx, ..)| ctx != ui.ctx()) {
            self.built = self.build(rect.size()).map(|view| (ui.ctx().clone(), view, gpu()));
        }
        let Some((_, view, lanes)) = &mut self.built else {
            return Readiness::Waiting;
        };
        let beams = lanes.as_mut().map(|lanes| lanes as &mut dyn BeamProvider);
        let theme = lane_theme(ui);
        view.show(ui, rect, (&theme, beams), None);
        Readiness::Ready
    }
}
