//! The timeline as a picture (TL-61): one lane alone or every lane, over a span, drawn from a copy of the view.

use crate::curves::Curves;
use crate::drawn::{CLOCK_NAME, Drawn, Now, WINDOW_SPAN, project_colours, run_of, view_on};
use crate::facts::Facts;
use crate::head::Heads;
use crate::lane_folds::LaneFolds;
use crate::notes::lane_notes;
use crate::pictures::gpu;
use crate::{compared, folds};
use core::time::Duration;
use eventfull_timeline::surface::SurfaceProvider;
use eventfull_timeline::theme;
use eventfull_timeline::widget::{Frame, Timeline};
use eventfull_view::arrange::NarrowRuler;
use eventfull_view::comments::CommentView;
use eventfull_view::heatmap::{AxisDirection, LevelsShown};
use eventfull_view::status::LaneState;
use eventfull_view::{LayoutOwned, ViewSettings, ViewState};
use std::sync::Arc;
use sw_api_types::{TimeRange, TrackId};
use sw_capture::eventfull_store::LaneTrack;
use sw_capture::{Captures, Tick, TickSpan};
use sw_commands::Commands;
use sw_export_ui::{DrawsPicture, PictureOf, PictureRequest, PictureView, Readiness, RenderState};
use sw_jobs::heads::Head;
use sw_linked_ui::exporting::fact;
use sw_linked_ui::exporting::{range, ticks};
use sw_linked_ui::linked::lane_theme;
use sw_linked_ui::names::lane_name;
use sw_models_ui::{ModelLanes, OfTracks};

/// The passes after which the lanes of a running recording are taken as they are: its store never comes to rest.
const LIVE_PASSES: u32 = 300;
/// The passes after which the lanes of a running recording are taken for a frame of a film, once their bins are built.
const LIVE_FILM_PASSES: u32 = 4;
/// The place of the picture of one lane among those of a lane's menu.
const LANE: usize = 0;
/// The place of the picture of the timeline there.
pub(crate) const TIMELINE: usize = 1;
/// The size first offered for a picture of one lane, in points: at least this wide.
const LANE_SIZE: egui::Vec2 = egui::vec2(480.0, 240.0);

/// The timeline as it stood when its picture was asked.
pub(crate) struct Lanes {
    commands: Commands,
    captures: Captures,
    view: ViewState,
    /// Where the playhead stood when the picture was asked.
    stood: Option<Tick>,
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
    /// The models of the tracks with one of their own.
    models: OfTracks,
    /// Whether the session recorded.
    live: bool,
    /// The lane whose menu asked for it.
    lane: LaneTrack,
    /// The one picture drawn next.
    of: PictureOf,
    /// Whether it is drawn again and again, as the frames of a film.
    is_film: bool,
    /// The timeline in the context it was last drawn in.
    built: Option<BuiltLanes>,
}

/// A timeline over the store of [Lanes], in one context.
pub(crate) struct BuiltLanes {
    ctx: egui::Context,
    pub(crate) timeline: Timeline,
    lanes: Option<ModelLanes>,
    pub(crate) view: ViewState,
    layout: LayoutOwned,
    facts: Facts,
    passes: u32,
}

impl Lanes {
    /// A copy of `drawn`, which `ctx` showed in the session of `commands` at `now` with `heads`, for the menu of `lane`.
    ///
    /// # Errors
    ///
    /// When the view cannot stand still.
    pub(crate) fn of(
        ctx: &egui::Context,
        (commands, heads, now): (&Commands, &Heads, Now),
        (drawn, lane): (&Drawn, LaneTrack),
    ) -> Result<Self, String> {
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
            captures: drawn.captures.clone(),
            stood: view.cursor(),
            view,
            layout: drawn.layout.clone(),
            name: drawn.name.clone(),
            run: drawn.run(now),
            marks_to: now.marks_to(),
            scroll: drawn.timeline.lane_scroll(),
            levels: crate::levels::given(ctx),
            texts: heads.texts.clone(),
            states: drawn.marked.iter().filter_map(state).collect(),
            models: sw_models_ui::of_tracks(ctx, (commands, commands.focused())),
            live: now.records,
            lane,
            of: PictureOf { view: LANE, span: None, at: None, beside: None },
            is_film: false,
            built: None,
        })
    }

    /// The lane of `track` in the session of `commands`, over `span` or all it holds, for a picture without a timeline on
    /// screen: with the project's layout, as a timeline that opens shows it.
    ///
    /// # Errors
    ///
    /// When no view can be made of the session.
    pub(crate) fn alone(ctx: &egui::Context, commands: &Commands, (track, span): (TrackId, Option<TimeRange>)) -> Result<Self, String> {
        let captures = commands.captures();
        let mut view = view_on(captures.clock().clone(), WINDOW_SPAN)?;
        view.set_following(false).map_err(|e| e.to_string())?;
        folds::Folds::of(commands).apply(&mut view)?;
        let known = commands.known_analyses();
        let (mut layout, _) = compared::Kept::of(commands, ("session", LaneFolds::given(ctx)));
        for map in known.heat_maps.iter().filter(|map| map.settings.low_end_on_top) {
            // as the timeline does as it first shows one: what the project keeps of a lane stands
            if layout.lane(map.output.track).is_none() {
                layout.lane_mut(map.output.track).fixed_axis = AxisDirection::Falling;
            }
        }
        let tracks = captures.lanes().map_err(|e| e.to_string())?;
        let _ = Curves::default().follow((captures.store(), &tracks), &mut layout);
        let now = Now {
            at: Tick(commands.now().raw()),
            records: commands.records(),
            empty: false,
            runs: commands.runs_extent(),
            folds: folds::Folds::of(commands),
            demo: false,
        };
        let hull = || sw_linked_ui::exporting::source(commands, &captures, track).hull();
        let span = span.or_else(hull);
        Ok(Self {
            commands: commands.clone(),
            stood: None,
            view,
            layout,
            name: commands.session_name(),
            run: run_of(now, now.at),
            marks_to: now.marks_to(),
            scroll: 0.0,
            levels: crate::levels::given(ctx),
            texts: sw_jobs::heads::of(&known, folds::Folds::of(commands).wall_zero()),
            states: Vec::new(),
            models: sw_models_ui::of_tracks(ctx, (commands, commands.focused())),
            live: now.records,
            lane: LaneTrack::of(track),
            of: PictureOf { view: LANE, span, at: None, beside: None },
            is_film: false,
            built: None,
            captures,
        })
    }

    /// The lanes of `tracks` in the session of `commands`, all that are not hidden where it names none, over `span` or all they
    /// hold, for a picture without a timeline on screen.
    ///
    /// # Errors
    ///
    /// When the session holds no recording, or no view can be made of it.
    pub(crate) fn every(ctx: &egui::Context, commands: &Commands, (tracks, span): (&[TrackId], Option<TimeRange>)) -> Result<Self, String> {
        let known = commands.captures().lanes().map_err(|e| e.to_string())?;
        let first = tracks.first().copied().or_else(|| known.facts().next().map(|facts| facts.id));
        let first = first.ok_or("The project holds no recording yet")?;
        let mut lanes = Self::alone(ctx, commands, (first, span))?;
        for facts in known.facts().filter(|_| !tracks.is_empty()) {
            let of = known.track_of(facts.lane()).track;
            let lane = lanes.layout.lane_mut(facts.lane());
            lane.hidden = !tracks.contains(&of);
            lane.folded &= lane.hidden;
        }
        let hull = |track: &TrackId| sw_linked_ui::exporting::source(commands, &lanes.captures, *track).hull();
        let both = |a: TimeRange, b: TimeRange| TimeRange { start: a.start.min(b.start), end: a.end.max(b.end) };
        let all = if tracks.is_empty() {
            lanes.run.map(range)
        } else {
            tracks.iter().filter_map(hull).reduce(both)
        };
        lanes.of = PictureOf { view: TIMELINE, span: span.or(all), at: None, beside: None };
        Ok(lanes)
    }

    /// The lanes of cameras that the picture shows.
    pub(crate) fn cameras(&self) -> Result<Vec<LaneTrack>, String> {
        let store = self.captures.store();
        if self.of.view == LANE {
            return Ok(Vec::from_iter(sw_camera::is_camera_lane(store, self.lane.track).then_some(self.lane)));
        }
        let known = self.captures.lanes().map_err(|e| e.to_string())?;
        let lanes = known.facts().map(|facts| facts.lane());
        Ok(lanes.filter(|lane| sw_camera::is_camera_lane(store, known.track_of(*lane).track)).collect())
    }

    /// Where the bodies of `cameras` are as last drawn, all of `room` where the one lane shown has no place yet.
    pub(crate) fn bodies(&self, cameras: &[LaneTrack], room: egui::Rect) -> Vec<egui::Rect> {
        let timeline = self.built.as_ref().map(|built| &built.timeline);
        if self.of.view == LANE {
            let body = timeline.and_then(Timeline::bodies_rect).unwrap_or(room);
            return cameras.iter().map(|_| body).collect();
        }
        cameras.iter().filter_map(|lane| timeline?.lane_rect(*lane)).collect()
    }

    /// The session's name.
    pub(crate) fn session_name(&self) -> &str {
        &self.name
    }

    /// The span drawn next, where one is set.
    pub(crate) fn span(&self) -> Option<TimeRange> {
        self.of.span
    }

    /// The lane whose menu asked for it, or the one it shows alone.
    pub(crate) fn track(&self) -> TrackId {
        self.lane.track
    }

    /// Moves the playhead, and the time shown to `span`: the next pass draws it so, in the timeline built already.
    ///
    /// # Errors
    ///
    /// When a view cannot show `span`.
    pub(crate) fn go_to(&mut self, at: Tick, span: TimeRange) -> Result<(), String> {
        let shown = ticks(span).filter(|span| !span.is_instant()).ok_or("The span has no length")?;
        self.view.fit(shown).map_err(|e| e.to_string())?;
        self.is_film = true;
        self.of.span = Some(span);
        self.view.set_cursor(Some(at));
        if let Some(built) = &mut self.built {
            built.view.set_cursor(Some(at));
            built.passes = 0;
        }
        Ok(())
    }

    /// The name on the lane.
    pub(crate) fn lane_name(&self) -> String {
        lane_name(&self.captures, self.lane.track)
    }

    /// The timeline as last drawn, with the captures it reads.
    pub(crate) fn drawn(&self) -> Option<(&BuiltLanes, &Captures)> {
        Some((self.built.as_ref()?, &self.captures))
    }

    /// What the window asks about, the view `points` large on screen.
    pub(crate) fn request(&self, points: egui::Vec2) -> PictureRequest {
        let lane = self.lane_name();
        let project = fact("Project", self.name.as_str());
        PictureRequest {
            views: vec![
                PictureView {
                    label: "This lane",
                    about: "The lane alone, with its head and the time axis",
                    title: lane.clone(),
                    facts: vec![project.clone(), fact("Lane", lane)],
                    points: egui::vec2(points.x.max(LANE_SIZE.x), LANE_SIZE.y),
                    no_span: None,
                    extent: None,
                },
                PictureView {
                    label: "The timeline",
                    about: "Every lane the timeline shows now",
                    title: format!("{} timeline", self.name),
                    facts: vec![project],
                    points,
                    no_span: None,
                    extent: self.run.map(range),
                },
            ],
        }
    }

    /// The timeline in `ctx`, its bodies drawn by `lanes`.
    fn build(&self, ctx: &egui::Context, lanes: Option<ModelLanes>) -> BuiltLanes {
        let (view, store, commands) = (self.view.clone(), self.captures.store(), &self.commands);
        let is_alone = self.of.view == LANE;
        let mut timeline = Timeline::new(Arc::clone(store), ctx, &view);
        timeline.set_decoders(Arc::new(commands.lane_decoders()));
        timeline.set_lane_notes(Some(lane_notes(Arc::clone(store), commands.clone())));
        let named = commands.clone();
        timeline.set_run_names(Some(Box::new(move |run| named.file_of(run))));
        timeline.set_comments((!is_alone).then(|| CommentView::new(view.clock().key())));
        timeline.set_levels_default(self.levels);
        timeline.set_own_bar(false);
        timeline.set_transport_bar(false);
        timeline.set_transport_keys(false);
        timeline.set_now(self.marks_to);
        let mut layout = self.layout.clone();
        if is_alone {
            timeline.set_alone(Some(self.lane));
            layout.lane_mut(self.lane).folded = false;
        } else {
            timeline.set_lane_scroll(self.scroll);
        }
        for (lane, state) in &self.states {
            timeline.set_lane_status(*lane, Some(state.clone()));
        }
        BuiltLanes {
            ctx: ctx.clone(),
            timeline,
            lanes,
            view,
            layout,
            facts: Facts::of_session(commands),
            passes: 0,
        }
    }
}

impl BuiltLanes {
    /// Whether what was drawn last is whole, or enough of it for a `live` lane, in a film after fewer passes.
    fn is_ready(&self, live: bool, is_film: bool) -> bool {
        let is_built = !self.timeline.bins_pending();
        let is_enough = self.passes >= LIVE_PASSES || (is_film && is_built && self.passes >= LIVE_FILM_PASSES);
        (self.timeline.settled() && is_built) || (live && is_enough)
    }

    /// Shows exactly `span`; whether the window moved. A gap folded takes less room, and which gaps there are is known once
    /// the lanes were drawn: so it is asked before each pass.
    fn show_span(&mut self, span: Option<TickSpan>) -> Result<bool, String> {
        let Some(span) = span else { return Ok(false) };
        let before = self.view.window();
        // the timeline drawn last gave the view its own glide: the frames of a film stand
        self.view.set_glide_length(Duration::ZERO);
        self.view.fit(span).map_err(|e| e.to_string())?;
        let after = self.view.window();
        Ok((before.start().get(), before.end().get()) != (after.start().get(), after.end().get()))
    }

    /// Gives `lane` all the room there is for lanes; whether that changed its size.
    fn fill(&mut self, lane: LaneTrack) -> bool {
        let orientation = self.layout.arrangement.orientation;
        let room = Some(self.timeline.lanes_view_px().round().clamp(1.0, f32::from(u16::MAX)) as u16);
        let def = self.layout.lane_mut(lane);
        let changed = def.size_px(orientation) != room;
        def.set_size_px(orientation, room);
        changed
    }
}

/// The settings of `view`, for a window with no room beside the span it fits.
fn exact(view: &ViewState) -> Result<ViewSettings, String> {
    let settings = view.settings();
    ViewSettings::new(settings.span_min(), None, settings.zoom_step(), 0.0)
        .and_then(|exact| exact.with_idle_min(settings.idle_min()))
        .map_err(|e| e.to_string())
}

impl DrawsPicture for Lanes {
    fn begin(&mut self, of: PictureOf) -> Result<(), String> {
        self.view.set_glide_length(Duration::ZERO);
        let settings = exact(&self.view)?;
        self.view.set_settings(settings).map_err(|e| e.to_string())?;
        if let Some(span) = of.span {
            let span = ticks(span).filter(|span| !span.is_instant()).ok_or("The span has no length")?;
            self.view.fit(span).map_err(|e| e.to_string())?;
        }
        self.view.set_cursor(of.at.map_or(self.stood, |at| Some(Tick(at.raw()))));
        (self.of, self.built) = (of, None);
        Ok(())
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &RenderState) -> Readiness {
        if !theme::install_fonts(ui.ctx()) {
            return Readiness::Waiting;
        }
        if self.built.as_ref().is_none_or(|built| built.ctx != *ui.ctx()) {
            self.built = Some(self.build(ui.ctx(), gpu(ui.ctx(), state).map(|lanes| ModelLanes::of_picture(lanes, &self.models))));
        }
        let Some(built) = &mut self.built else { return Readiness::Waiting };
        built.passes = built.passes.saturating_add(1);
        let Ok(mut moved) = built.show_span(self.of.span.and_then(ticks)) else {
            return Readiness::Waiting;
        };
        built.timeline.set_project_colours(Some(project_colours(ui, &self.commands)));
        let frame = Frame {
            title: &self.name,
            clock_name: CLOCK_NAME,
            markers: &[],
            run: self.run,
            narrow_ruler: NarrowRuler::AsSet,
        };
        let (rect, theme) = (ui.available_rect_before_wrap(), lane_theme(ui));
        let lanes = built.lanes.as_mut().map(|lanes| lanes.lanes() as &mut dyn SurfaceProvider);
        let shown = built.timeline.show_with(ui, rect, &theme, &mut built.view, &mut built.layout, &frame, lanes, None);
        // a lane's height and head are known once it was drawn: what they change shows in the next pass
        moved |= built.facts.give(&mut built.timeline, self.captures.store(), &self.texts);
        moved |= self.of.view == LANE && built.fill(self.lane);
        if shown.is_ok() && !moved && built.is_ready(self.live, self.is_film) {
            Readiness::Ready
        } else {
            Readiness::Waiting
        }
    }
}
