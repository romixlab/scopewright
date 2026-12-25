//! The timeline as a picture (TL-61): the entry in a lane's menu, and the copy of the lanes that is drawn.

use crate::drawn::{CLOCK_NAME, Chosen, Drawn, Now, project_colours};
use crate::facts::Facts;
use crate::head::Heads;
use crate::linked::lane_theme;
use crate::names::times_words;
use crate::notes::lane_notes;
use crate::pictures::{Drawing, Pictures, fact};
use eventfull_gpu::GpuLanes;
use eventfull_timeline::surface::SurfaceProvider;
use eventfull_timeline::theme;
use eventfull_timeline::widget::{Frame, LaneAction, LaneActions, Timeline};
use eventfull_view::arrange::NarrowRuler;
use eventfull_view::comments::CommentView;
use eventfull_view::heatmap::LevelsShown;
use eventfull_view::status::LaneState;
use eventfull_view::{LayoutOwned, ViewState};
use std::sync::Arc;
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use sw_export_ui::{PictureRequest, Readiness};
use sw_jobs::heads::Head;

/// The id of the entry in a lane's menu.
const ENTRY: &str = "picture";
/// The passes after which the lanes of a running recording are taken as they are: its store never comes to rest.
const LIVE_PASSES: u32 = 300;

/// Opens a picture of the timeline `drawn` in `ui` when that was `chosen` in a lane's menu, and shows the window;
/// what else was chosen.
pub(crate) fn frame(
    pictures: &mut Pictures,
    ui: &egui::Ui,
    (commands, heads, now): (&Commands, &Heads, Now),
    drawn: &Drawn,
    mut chosen: Chosen,
) -> Chosen {
    if chosen.0.take_if(|entry| entry.id == ENTRY).is_some() {
        match Lanes::of(ui.ctx(), (commands, heads, now), drawn) {
            Ok(lanes) => {
                let request = lanes.request(ui.max_rect().size());
                pictures.open(request, Box::new(lanes));
            }
            Err(error) => sw_panels::notice::raise(ui.ctx(), "No picture", error),
        }
    }
    pictures.show(ui.ctx());
    chosen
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
