//! What the panel draws its session with ([Drawn]): the timeline with its view and layout, and how the view moves
//! with the session from frame to frame.

use crate::comments::Sending;
use crate::facts::Facts;
use crate::head::{Heads, OnHeads};
use crate::lane_folds::LaneFolds;
use crate::lead::Stand;
use crate::logic_rows::LogicRows;
use crate::place::Put;
use crate::play::Playback;
use crate::{compared, folds, glide, hints, notes, place, transport};
use eventfull_time::{Clock, FloatSecs};
use eventfull_timeline::active::TimelineId;
use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::{ColourHook, Frame, HeadExtras, LaneActionChosen, LaneActions, SelectionActions, Timeline, UnsavedChosen};
use eventfull_view::arrange::NarrowRuler;
use eventfull_view::comments::{CommentView, CommentWriter};
use eventfull_view::heatmap::AxisDirection;
use eventfull_view::status::LaneState;
use eventfull_view::{LayoutOwned, PlayClock, ViewState, Window};
use std::sync::Arc;
use sw_api_types::ww_si::Secs;
use sw_api_types::{SessionTime, TrackId};
use sw_capture::Captures;
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_capture::{Tick, TickSpan};
use sw_commands::{Commands, RunsExtent};
use sw_delay::Frame as DrawnFrame;
use sw_linked_ui::linked;
use sw_models_ui::ModelLanes;
use ve_theme::Tokens;

/// The session time a fresh panel shows.
pub(crate) const WINDOW_SPAN: Secs<u32> = Secs::new(10);
/// The reference clock's name in the ruler's head.
pub(crate) const CLOCK_NAME: &str = "session time · 1 ns";

/// What the panel draws with: the timeline, its view and layout, and the lane bodies on the GPU.
pub(crate) struct Drawn {
    /// The count of the session's stores it was built on ([Commands::stores]); another count rebuilds it.
    pub(crate) stores: u64,
    pub(crate) timeline: Timeline,
    /// The store the timeline reads.
    store: Arc<Store>,
    /// The window it is drawn in.
    window: sw_panels::Home,
    /// The project it draws, as the tile's places tell it from the others.
    pub(crate) home: place::Home,
    /// The captures the timeline reads, where a played file's sound is read too.
    pub(crate) captures: Captures,
    pub(crate) view: ViewState,
    /// The clock the view's playhead moves by, the timeline's too, so play goes on from a frame drawn to one not.
    pub(crate) clock: Arc<dyn PlayClock>,
    pub(crate) layout: LayoutOwned,
    /// The session's name, which heads the window.
    pub(crate) name: String,
    /// The keeper of the layout in the project.
    pub(crate) kept: compared::Kept,
    /// The span bars' painter; none without a wgpu render state, when only the labels draw.
    pub(crate) lanes: Option<ModelLanes>,
    /// Where the lanes were on screen in the last frame.
    pub(crate) lanes_area: egui::Rect,
    /// Whether the session recorded or a file played at the last frame: follow turns on as either starts, off as it
    /// stops.
    moved: bool,
    /// Who holds the window while the session records.
    pub(crate) replay: transport::Replay,
    /// Where the run ends for the overview strip while a run is written or none is there yet: the session's time while
    /// it records, follows or holds nothing yet, held still otherwise.
    run_end: Tick,
    /// How the session's gaps fold by default, as last set: a change, such as its first dated run, sets it again.
    folds: Option<folds::Folds>,
    /// The heat-map lanes set falling as they first showed, at most a session's `HEAT_MAPS_MAX` (TL-266): a turn in
    /// a lane's menu after that stands.
    fallen: Vec<TrackId>,
    /// How lanes fold by the app's settings, as last set in the layout (TL-318).
    lane_folds: LaneFolds,
    /// The lanes of plain numbers that it made curves (TL-378).
    curves: crate::curves::Curves,
    /// What the lanes' heads were given to say (TL-320).
    facts: Facts,
    /// Whether a frame drew it.
    drawn: bool,
    /// [Commands::looks_revision] as of the decoders the timeline has.
    looks: u64,
    /// The lanes that a value of any type splits into (TL-381).
    pub(crate) splits: sw_field_views_ui::Splits,
    /// The edits of how its lanes are arranged (TL-389).
    arranged: crate::arranged::Taken,
    /// The lanes that other views give it (FILE-36).
    given: crate::given_lanes::GivenLanes,
    /// Draws the window again when a look answered (SCR-12), or lanes were chosen or arranged (TL-381, TL-389).
    _answers: sw_commands::Listening,
    /// The lanes given a state in the last frame.
    pub(crate) marked: Vec<LaneTrack>,
    /// Whose lead it follows (AI-5).
    pub(crate) lead: crate::lead::Lead,
    /// Who looks from another PC (SHR-3).
    pub(crate) people: crate::people::People,
    /// The project's markers (TL-366).
    pub(crate) marks: crate::marks::Marks,
    /// The names of the rows of its digital lanes, and where their captures triggered (LA-4).
    pub(crate) rows: LogicRows,
    /// The filters of the lanes (TL-380).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) filters: crate::lane_filters::LaneFilters,
    /// The signs of the scripts that wait for an item of a lane (SCR-15).
    pub(crate) waits: sw_script_track_ui::OnHeads,
    /// The keep rules of its tracks (REC-27).
    pub(crate) keep: sw_keep_rules_ui::KeepRules,
    /// The connection the menu of its lane is about (NET-6).
    #[cfg(not(target_arch = "wasm32"))]
    connection: crate::packets::Meant,
    /// What the menu of the selection and a drawing on the lanes keep (PLAT-79).
    pub(crate) own: crate::selected::Own,
}

/// The host's colour for each project open, read through `commands`, resolved against `ui`'s current theme, for
/// eventfull's lane heads and source badges (PLAT-8, TRK-22).
pub(crate) fn project_colours(ui: &egui::Ui, commands: &Commands) -> ColourHook {
    let tokens = Tokens::of_ui(ui);
    let commands = commands.clone();
    Box::new(move |project| tokens.colors.cat.get(usize::from(commands.project_colour(project)?.get())).copied())
}

/// What draws the window `home` is in again, from any thread.
fn woken(home: &sw_panels::Home) -> sw_commands::Wake {
    let home = home.clone();
    Arc::new(move || home.repaint())
}

/// The view of a timeline, and what moves it from frame to frame: what a timeline of another layout goes on with.
pub(crate) struct Held {
    pub(crate) view: ViewState,
    moved: bool,
    replay: transport::Replay,
    run_end: Tick,
    /// What its lanes' heads said; `None` before a first timeline.
    facts: Option<Facts>,
}

impl Held {
    /// A view on the session of `commands` as it opens, linked with the other views of the window `ctx`.
    fn new(commands: &Commands, ctx: &egui::Context) -> Result<Self, String> {
        let clock = commands.captures().clock().clone();
        let key = clock.key();
        let mut view = view_on(clock, WINDOW_SPAN)?;
        // Nothing moves until the session records or a file plays: an idle session holds the view still.
        view.set_following(false).map_err(|e| e.to_string())?;
        glide::open(&mut view, commands, &linked::view_context(ctx, key))?;
        Ok(Self {
            view,
            moved: false,
            replay: transport::Replay::default(),
            run_end: Tick(commands.now().raw()),
            facts: None,
        })
    }

    /// Whether its playhead moves.
    pub(crate) fn plays(&self) -> bool {
        self.view.transport().playing().is_some()
    }
}

/// The project's name, which follows a rename and a first save (FILE-14); the demo loop's at rest stands in for it.
fn name_at(now: Now, commands: &Commands) -> String {
    if now.demo {
        sw_demo::NAME.to_owned()
    } else {
        commands.session_name()
    }
}

/// Has `timeline` name its runs by their files, and write comments and paths through `commands`.
fn write_by(timeline: &mut Timeline, commands: &Commands, (key, sending): (sw_capture::ClockKey, &Sending)) {
    let named = commands.clone();
    timeline.set_run_names(Some(Box::new(move |run| named.file_of(run))));
    timeline.set_comments(Some(CommentView::new(key)));
    timeline.set_comment_writer(sending.outbox(commands).map(|outbox| Box::new(outbox) as Box<dyn CommentWriter>));
    timeline.set_path_writer(Some(Box::new(crate::convention::AsPerson(commands.clone()))));
}

/// The timeline `id` of what `captures` holds on `view`, played by `clock`, with the looks of `commands`.
fn begun(
    commands: &Commands,
    (captures, view, ctx): (&Captures, &ViewState, &egui::Context),
    (clock, id): (&Arc<dyn PlayClock>, TimelineId),
) -> Timeline {
    let mut timeline = Timeline::new(Arc::clone(captures.store()), ctx, view);
    // a tile that shows another project stays the active one
    timeline.set_id(id);
    timeline.set_play_clock(Arc::clone(clock));
    timeline.set_decoders(Arc::new(commands.lane_decoders()));
    timeline
}

impl Drawn {
    /// The timeline of the session of `commands`, on the view `held` where it goes on with one.
    pub(crate) fn new(
        commands: &Commands,
        (ctx, window): (&egui::Context, &sw_panels::Home),
        ((actions, spans), sending): (Menus, &Sending),
        (clock, id): (Arc<dyn PlayClock>, TimelineId),
        held: Option<Held>,
    ) -> Result<Self, String> {
        // Counted first: a store taken after a move is drawn again at the next frame, never missed.
        let stores = commands.stores();
        let captures = commands.captures();
        let key = captures.clock().key();
        let held = held.map_or_else(|| Held::new(commands, ctx), Ok)?;
        let Held { view, moved, replay, run_end, facts } = held;
        // TODO(AI-8): put each actor's Who lane beside the device tracks its acts touched.
        // counted first, as the stores: a look chosen meanwhile is taken at the next frame
        let looks = commands.looks_revision();
        let mut timeline = begun(commands, (&captures, &view, ctx), (&clock, id));
        let marks = crate::marks::Marks::default();
        let splits = sw_field_views_ui::Splits::new(commands);
        let arranged = crate::arranged::Taken::new(commands);
        #[cfg(not(target_arch = "wasm32"))]
        let actions = actions.map(|rest| splits.on_lanes(commands.clone(), rest));
        #[cfg(not(target_arch = "wasm32"))]
        let connection = crate::packets::Meant::default();
        #[cfg(not(target_arch = "wasm32"))]
        let actions = actions.map(|rest| crate::packets::on_lanes(connection.clone(), captures.clone(), rest));
        let rows = LogicRows::default();
        #[cfg(not(target_arch = "wasm32"))]
        let filters = crate::lane_filters::LaneFilters::new(commands, woken(window));
        #[cfg(not(target_arch = "wasm32"))]
        let actions = Some(filters.on_lanes(commands.clone(), actions));
        let keep = sw_keep_rules_ui::KeepRules::default();
        timeline.set_lane_actions(Some(rows.on_lanes(marks.on_lanes(Some(keep.on_lanes(commands.clone(), actions))))));
        timeline.set_selection_actions(spans);
        timeline.set_lane_notes(Some(splits.noted(notes::lane_notes(Arc::clone(captures.store()), commands.clone()))));
        write_by(&mut timeline, commands, (key, sending));
        let facts = Facts::going_on(facts, &mut timeline, commands);
        let lanes = crate::xy::gpu_lanes(ctx, window).map(ModelLanes::new);
        let lane_folds = LaneFolds::given(ctx);
        let (layout, kept) = compared::Kept::of(commands, ("session", lane_folds));
        // a lane the project keeps settings of has had its axis set, and a person may have turned it since
        let fallen = layout.lanes.iter().map(|lane| lane.track).collect();
        Ok(Self {
            stores,
            timeline,
            store: Arc::clone(captures.store()),
            window: window.clone(),
            home: place::Home::of(&captures),
            captures: captures.clone(),
            view,
            clock,
            layout,
            name: commands.session_name(),
            kept,
            lanes,
            lanes_area: egui::Rect::NOTHING,
            moved,
            replay,
            run_end,
            folds: None,
            fallen,
            lane_folds,
            curves: crate::curves::Curves::default(),
            facts,
            drawn: false,
            looks,
            splits,
            arranged,
            given: crate::given_lanes::GivenLanes::default(),
            _answers: commands.on_looks(woken(window)),
            marked: Vec::new(),
            lead: crate::lead::Lead::default(),
            people: crate::people::People::default(),
            marks,
            rows,
            #[cfg(not(target_arch = "wasm32"))]
            filters,
            waits: sw_script_track_ui::OnHeads::default(),
            keep,
            #[cfg(not(target_arch = "wasm32"))]
            connection,
            own: crate::selected::Own::default(),
        })
    }

    /// Its view, for a timeline that goes on with it.
    pub(crate) fn into_held(self) -> Held {
        let Self { view, moved, replay, run_end, facts, .. } = self;
        Held { view, moved, replay, run_end, facts: Some(facts) }
    }

    /// Puts it, new, where `places` keep it, as far as `put` says.
    ///
    /// # Errors
    ///
    /// The window could not move there.
    pub(crate) fn put(&mut self, ctx: &egui::Context, commands: &Commands, (places, put): (&place::Places, Put)) -> Result<(), String> {
        if put == Put::Zoom {
            return places.zoom(self);
        }
        // the last play may still be on its way to the session: the views share where it stopped
        if put == Put::AtPlayhead && !sw_script_track_ui::is_leaving(ctx) {
            let playhead = commands.playhead().map(|at| Tick(at.raw()));
            self.view.set_cursor(playhead.or(self.view.cursor()));
        }
        if places.put(self, glide::recorded(commands), put)? && commands.records() {
            // left off the live edge of a recording: the window stays there, and the follow button goes back
            self.view.set_following(true).map_err(|e| e.to_string())?;
            self.view.pan(FloatSecs::of(0.0)).map_err(|e| e.to_string())?;
            self.moved = true;
        }
        Ok(())
    }

    /// Gives each lane of `states` its state, the last where it has several, and those no longer among them none:
    /// failed with why (TL-315), or computing while its new result does not show (TL-361).
    pub(crate) fn mark(&mut self, states: Vec<(LaneTrack, LaneState)>) {
        for lane in core::mem::take(&mut self.marked) {
            self.timeline.set_lane_status(lane, None);
        }
        for (lane, state) in states {
            self.timeline.set_lane_status(lane, Some(state));
            self.marked.push(lane);
        }
    }

    /// Sets the axis of each heat-map lane of `falling` falling, once, as it first shows (TL-266).
    pub(crate) fn fall(&mut self, falling: &[TrackId]) {
        for &track in falling {
            if !self.fallen.contains(&track) {
                self.layout.lane_mut(track).fixed_axis = AxisDirection::Falling;
                self.fallen.push(track);
            }
        }
    }

    /// Draws a frame of the session at `now`; the entry chosen in a lane's menu and the choice on an unsaved lane's
    /// band, if one was, and where the lanes are on screen. `commands` resolves a comparison's lane heads and source
    /// badges to their project's colour (TRK-22); `heads` is what the lanes' heads hold besides. A channel picked on a
    /// head answers as its entry in the lane's menu.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        (now, playback): (Now, &mut Playback),
        (commands, heads): (&Commands, &Heads),
    ) -> Result<(Chosen, egui::Rect), String> {
        let drawing = linked::draws(ui.ctx(), self.view.clock().key());
        self.follow_changes(ui, commands);
        #[cfg(not(target_arch = "wasm32"))]
        self.drive(ui.ctx(), (now, playback))?;
        self.follow(now, playback)?;
        let mut theme = if ui.visuals().dark_mode { Theme::DARK } else { Theme::LIGHT };
        crate::spotlight::follow(ui.ctx(), &mut self.timeline, &mut theme);
        self.glide_to_given(ui.ctx(), commands, &theme)?;
        self.name = name_at(now, commands);
        self.splits.recorded_to(self.run(now).map(TickSpan::end));
        self.meet(ui, commands);
        let stood = Stand::of(&self.view, self.lanes_area);
        let rect = room(ui, commands);
        crate::selected::prepare(ui, commands, self);
        let session = crate::marks::Session { commands, captures: &self.captures };
        let orientation = self.layout.arrangement.orientation;
        self.marks.before(ui, session, (&self.timeline, &self.view, self.lanes_area, orientation));
        #[cfg(not(target_arch = "wasm32"))]
        self.connection.follow(ui, self.marks.clicked_items(), self.view.selection());
        let frame = Frame {
            title: &self.name,
            clock_name: CLOCK_NAME,
            markers: &[],
            run: self.run(now),
            narrow_ruler: NarrowRuler::AsSet,
        };
        let lanes = self.lanes.as_mut().map(|lanes| lanes.follow(ui.ctx(), (commands, commands.focused())));
        let lanes = lanes.map(|lanes| lanes as &mut dyn eventfull_timeline::surface::SurfaceProvider);
        let mut on_heads = OnHeads {
            heads,
            #[cfg(not(target_arch = "wasm32"))]
            filters: &self.filters,
            waits: &self.waits,
            keep: &self.keep,
            clicked: None,
        };
        let named = (!on_heads.is_empty()).then_some(&mut on_heads as &mut dyn HeadExtras);
        let response = self
            .timeline
            .show_with(ui, rect, &theme, &mut self.view, &mut self.layout, &frame, lanes, named)
            .map_err(|e| e.to_string())?;
        let clicked = on_heads.clicked;
        crate::convention::tell_edit(ui.ctx(), commands, response.edit);
        ui.advance_cursor_after_rect(rect);
        self.seat(ui, rect);
        let [lanes_area, ruler] = hints::lanes_and_ruler(&theme, rect, (&self.layout, &frame), self.timeline.own_bar());
        self.lanes_area = lanes_area;
        self.show_marks(ui, (&theme, ruler), commands)?;
        let clock = self.view.clock().key();
        self.splits
            .follow(ui.ctx(), (commands, &self.store, self.looks), (&mut self.timeline, &self.layout, clock));
        self.lead.moved(stood, Stand::of(&self.view, self.lanes_area));
        self.settle(ui.ctx(), heads);
        hints::publish_pointer(ui.ctx(), self.timeline.id(), &self.view, self.lanes_area, self.layout.arrangement.orientation);
        self.mingle(ui, commands);
        crate::looked::answer(ui, commands, self);
        drawing.end(ui.ctx());
        self.tell_drawn(now.at, commands);
        let picked = crate::selected::follow(ui, commands, self, response.selection_action);
        let session = crate::marks::Session { commands, captures: &self.captures };
        let on_lane = response.lane_action.or(clicked).or_else(|| self.rows.chosen_on_bank());
        #[cfg(not(target_arch = "wasm32"))]
        let on_lane = on_lane.or_else(|| crate::packets::of_lane(picked.as_deref()));
        #[cfg(not(target_arch = "wasm32"))]
        let on_lane = self.filters.chosen(ui.ctx(), (commands, &mut self.timeline, &mut self.view), on_lane);
        #[cfg(not(target_arch = "wasm32"))]
        self.filters.show(ui, commands, (&self.timeline, self.lanes_area));
        let on_lane = self.keep.chosen(ui.ctx(), commands, on_lane);
        self.keep.show(ui.ctx());
        let (picked, on_lane) = self.marks.chosen(ui.ctx(), (session, &self.view), (picked, on_lane));
        let on_lane = self.rows.chosen(ui.ctx(), on_lane);
        let spanned = picked.and_then(|id| Some((id, self.view.selection().range()?)));
        Ok(((on_lane, response.unsaved, spanned), self.lanes_area))
    }

    /// Has the lanes follow what changed since the last frame: their colours and levels, folds, marks, looks, splits,
    /// filters and keep rules.
    fn follow_changes(&mut self, ui: &egui::Ui, commands: &Commands) {
        self.timeline.set_keep_actor(commands.timeline_actor());
        self.timeline.set_project_colours(Some(project_colours(ui, commands)));
        self.timeline.set_levels_default(crate::levels::given(ui.ctx()));
        self.timeline.set_least_level_span(crate::levels::least(ui.ctx()));
        self.lane_folds.follow(ui.ctx(), &mut self.layout);
        self.marks.follow(&self.captures, &mut self.timeline);
        self.arranged.take(commands, (&self.captures, &self.timeline), &mut self.layout);
        self.follow_looks(ui, commands);
        self.splits.take(commands, &mut self.layout);
        self.given.follow(ui.ctx(), commands.focused(), &mut self.timeline);
        #[cfg(not(target_arch = "wasm32"))]
        self.filters.follow(ui.ctx(), commands, (&mut self.timeline, &self.view));
        self.keep.follow(ui.ctx(), commands);
    }

    /// Tells the store that a frame begun at `begun` drew it, for the measure of how far its sources are behind (REC-26).
    fn tell_drawn(&self, begun: Tick, commands: &Commands) {
        // a window past its clock's range shows no time to tell
        let Ok(span) = self.view.window().visible(self.view.clock()) else {
            return;
        };
        let frame = DrawnFrame { begun, done: Tick(commands.now().raw()), span };
        self.captures
            .delays()
            .drawn(frame, |track| !self.layout.lane(track).is_some_and(|lane| lane.hidden));
    }

    /// Shows the lanes by the looks chosen now (SCR-12) and the names their rows have now (LA-4), where a choice, a script,
    /// what may run or a name changed.
    fn follow_looks(&mut self, ui: &egui::Ui, commands: &Commands) {
        let looks = commands.looks_revision();
        let is_renamed = self
            .rows
            .follow(ui, &self.captures, &mut self.timeline, (&self.view, self.lanes_area, &self.layout));
        if looks != self.looks || is_renamed {
            self.looks = looks;
            self.timeline.set_decoders(Arc::new(self.rows.decoders(commands)));
        }
    }

    /// Draws the marks on the `ruler`, and the pin at the time a comment on an area is placed at.
    fn show_marks(&mut self, ui: &mut egui::Ui, (theme, ruler): (&Theme, egui::Rect), commands: &Commands) -> Result<(), String> {
        let orientation = self.layout.arrangement.orientation;
        self.marks.show(ui, theme, &mut self.view, (ruler, orientation))?;
        let places = crate::marks::Places { lanes: self.lanes_area, ruler, orientation };
        self.marks.edit(ui, theme, &self.view, &places);
        self.rows.show(ui, theme, (&self.timeline, &self.view, self.lanes_area, orientation));
        crate::marks::show_pin(ui, theme, (&self.view, commands.focused()), &places)
    }

    /// Shows in the card of a comment on an area what it is about, read over `api` (TL-364).
    pub(crate) fn tell_areas(&mut self, commands: &Commands, api: &sw_panels::Api) {
        let mut cards = sw_areas_ui::comment::Cards::new(commands.clone(), api.clone());
        self.timeline.set_thread_part(Some(Box::new(move |ui, comment| cards.show(ui, comment))));
    }

    /// The panel, and its [sw_panels::Home] with it, moved to the window of `ctx`: what the last window's GPU drew is made
    /// again; the view, the selection and the folds stay.
    pub(crate) fn changed_window(&mut self, ctx: &egui::Context) {
        self.timeline.moved(ctx);
        self.lanes = crate::xy::gpu_lanes(ctx, &self.window).map(ModelLanes::new);
        self.drawn = false;
    }

    /// Gives the lanes just drawn what `heads` say of them. Their kinds, and so their heights and what their heads say,
    /// are known only once they were drawn: a frame that shows new ones is drawn again before it shows.
    fn settle(&mut self, ctx: &egui::Context, heads: &Heads) {
        let first = !core::mem::replace(&mut self.drawn, true);
        let tracks = Arc::clone(self.timeline.tracks());
        let curves = |layout: &mut LayoutOwned| self.curves.follow((&self.store, &tracks), layout);
        let is_curved = self.kept.by_itself(&mut self.layout, curves);
        if self.facts.give(&mut self.timeline, &self.store, &heads.texts) || first || is_curved {
            ctx.request_discard("the timeline's lanes are new");
            // Where egui draws no more passes the next frame has them.
            ctx.request_repaint();
        }
    }

    /// The run the session at `now` shows: from its first recording to the end of its last one, wherever they lie in
    /// the session's time, or on to [Self::run_end] while one is written. An empty session has none: the overview strip
    /// draws no window box over it. A file placed past the session's time ends the run, so play from a cursor on it
    /// does not wrap to the start (FILE-7).
    pub(crate) fn run(&self, now: Now) -> Option<TickSpan> {
        run_of(now, self.run_end)
    }

    /// Moves `playback`'s player on by a frame, asking `ctx` for the next one while it plays.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn drive(&mut self, ctx: &egui::Context, (now, playback): (Now, &mut Playback)) -> Result<(), String> {
        let (clock, run) = (self.view.clock().key(), self.run(now));
        let stage = crate::play::Stage {
            captures: &self.captures,
            clock,
            window: &self.window,
            ctx,
            run,
            now: now.at,
            records: now.records,
        };
        playback.drive(&mut self.view, &stage)?;
        if playback.plays() {
            ctx.request_repaint();
        }
        Ok(())
    }

    /// Moves the view with the session at `now`, unless a playhead holds the window ([transport::Replay]), and where
    /// the run ends.
    pub(crate) fn follow(&mut self, now: Now, playback: &Playback) -> Result<(), String> {
        self.turn_follow(now, playback)?;
        self.hold(now)?;
        // at rest the session's clock goes on past the last run, and follow stays with what there is
        let grows = now.records || now.runs.is_some_and(|runs| runs.open);
        if grows && self.replay == transport::Replay::Live {
            self.view.follow_to(now.at).map_err(|e| e.to_string())?;
        }
        if grows || now.empty {
            self.run_end = now.at;
        }
        self.timeline.set_now(now.marks_to());
        self.fold(now.folds)
    }

    /// Turns follow on as the session starts to record or a playhead to move, and off as the last of them stops.
    fn turn_follow(&mut self, now: Now, playback: &Playback) -> Result<(), String> {
        // the view's own play goes on with what turned follow on, and never turns it on alone
        let replays = self.moved && self.view.transport().playing().is_some();
        let moves = now.records || playback.plays() || replays;
        if moves == self.moved {
            return Ok(());
        }
        self.moved = moves;
        self.view.set_following(moves).map_err(|e| e.to_string())
    }

    /// Folds the view's gaps as `folds` says, when that changed since the last frame, such as by a first dated run.
    fn fold(&mut self, folds: folds::Folds) -> Result<(), String> {
        if self.folds != Some(folds) {
            self.folds = Some(folds);
            folds.apply(&mut self.view)?;
        }
        Ok(())
    }
}

/// The run the session at `now` shows, one still written going on to `run_end` ([Drawn::run]).
pub(crate) fn run_of(now: Now, run_end: Tick) -> Option<TickSpan> {
    if now.empty {
        return None;
    }
    let Some(runs) = now.runs else {
        return TickSpan::new(Tick(0), run_end);
    };
    let end = match runs.end.map(tick) {
        Some(end) if !runs.open => end,
        closed => run_end.max(closed.unwrap_or(run_end)),
    };
    TickSpan::new(tick(runs.start), end)
}

/// What a frame's person chose: an entry of a lane's menu, Save or Discard on an unsaved lane's band, an entry of the
/// selection's menu with the selected range.
pub(crate) type Chosen = (Option<LaneActionChosen>, Option<UnsavedChosen>, Option<(String, TickSpan)>);

/// The host's entries of a lane's menu and of the selection's.
pub(crate) type Menus = (Option<LaneActions>, Option<SelectionActions>);

/// `at` as a tick of the session's clock.
fn tick(at: SessionTime) -> Tick {
    Tick(at.raw())
}

/// The session as a frame draws it.
#[derive(Clone, Copy)]
pub(crate) struct Now {
    /// The session's time.
    pub(crate) at: Tick,
    /// Whether the session records.
    pub(crate) records: bool,
    /// Whether its store holds no track yet.
    pub(crate) empty: bool,
    /// Where its runs lie, such as a file placed past its time; `None` without one of its own, as in a comparison.
    pub(crate) runs: Option<RunsExtent>,
    /// How its gaps fold by default, by whether it holds a dated run (FILE-13).
    pub(crate) folds: folds::Folds,
    /// Whether the demo loop plays over it, at rest between scenes.
    pub(crate) demo: bool,
}

impl Now {
    /// How far each lane marks the time after its last stopped run as not recording (TL-276): up to now while the
    /// session records, else up to where its last run ends, so nothing grows once all stopped. `None`, up to the
    /// shown run's end, for a session without a closed run of its own, such as a comparison.
    pub(crate) fn marks_to(&self) -> Option<Tick> {
        if self.empty {
            None
        } else if self.records {
            Some(self.at)
        } else {
            self.runs.and_then(|runs| runs.end).map(tick)
        }
    }
}

/// A view on `clock` that shows `span` from time 0.
pub(crate) fn view_on(clock: Clock, span: Secs<u32>) -> Result<ViewState, String> {
    let anchor = eventfull_time::AxisAnchor::new(clock.key(), Tick(0));
    let window = Window::new(anchor, FloatSecs::of(0.0), FloatSecs::of(f64::from(span.get()))).map_err(|e| e.to_string())?;
    ViewState::new(clock, window).map_err(|e| e.to_string())
}

/// Where the timeline draws in `ui`: above the caption of a tour, which covers no lane.
fn room(ui: &egui::Ui, commands: &Commands) -> egui::Rect {
    let mut rect = ui.available_rect_before_wrap();
    rect.max.y -= sw_script_track_ui::ScriptTrack::caption_height(ui, commands);
    rect
}

#[cfg(test)]
mod tests {
    use super::{Now, RunsExtent, SessionTime, Tick, folds};
    use sw_api_types::ww_si::Nanos;

    #[test]
    fn marks_stop_at_the_last_closed_run_while_a_result_is_written_and_follow_a_recording() {
        // the store holds a run still open, a result being computed, long after the recording ended
        let runs = RunsExtent {
            start: SessionTime::new(Nanos::new(10)),
            end: Some(SessionTime::new(Nanos::new(30))),
            open: true,
        };
        let mut now = Now {
            at: Tick(9_000),
            records: false,
            empty: false,
            runs: Some(runs),
            folds: folds::Folds::TrueTime,
            demo: false,
        };
        assert_eq!(now.marks_to(), Some(Tick(30)), "nothing recorded since");
        now.records = true;
        assert_eq!(now.marks_to(), Some(Tick(9_000)), "the session records on");
        now.empty = true;
        assert_eq!(now.marks_to(), None);
    }
}
