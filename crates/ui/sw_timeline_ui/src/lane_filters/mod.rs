//! The filters of the lanes (TL-380): what matches shows as it is, the rest of the lane is dimmed. The session keeps the texts and
//! judges the items; here the timeline is given the results, and the person sets, reads and takes off a filter.

mod calls;
mod chip;
mod entries;
mod field;
mod given;
mod known;

use calls::{Call, Change};
use entries::Asked;
use eventfull_timeline::widget::{LaneActionChosen, LaneActions, Timeline};
use eventfull_view::ViewState;
use field::{Field, Place};
use given::{Given, NoMatches, Shown};
use known::{Goal, Known, Reads};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::TrackId;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::{Commands, Listening, Tick, Wake};
use sw_lane_filter::{Again, LaneState, TriedFilter};
use sw_panels::{Api, Started};

/// What a notice of a change not made is headed.
const NOT_CHANGED: &str = "The filter of the lane did not change";
/// What a notice of a track not made is headed.
const NO_TRACK: &str = "No track was made";
/// Why nothing is sent.
const NO_SESSION: &str = "No session answers here";

/// The filter of a lane, as it stands.
#[derive(Debug, Clone)]
struct Lane {
    track: TrackId,
    state: LaneState,
    /// The timeline draws the lane as without it.
    is_refused: bool,
}

/// The filters there are, shared with the menus that the timeline draws.
#[derive(Debug, Clone, Default)]
struct Lanes(Arc<Mutex<Told>>);

/// What the menus are told.
#[derive(Debug, Default)]
struct Told {
    lanes: Vec<Lane>,
    /// Why lanes have no match to go to, as the menu opened.
    no_matches: BTreeMap<LaneTrack, NoMatches>,
    is_menu_open: bool,
}

/// What the matches to go to depend on: the cursor, and each filter with whether it is judged to the end.
type LookedFor = (Option<Tick>, Vec<(TrackId, Arc<str>, bool)>);

impl Lanes {
    /// The filter of `lane`; a compared project's lane has none here.
    fn of(&self, lane: LaneTrack) -> Option<Lane> {
        if lane.project.is_some() {
            return None;
        }
        self.told().lanes.iter().find(|filter| filter.track == lane.track).cloned()
    }

    /// Why `lane` has no match to go to; nothing before that was looked for.
    fn no_matches(&self, lane: LaneTrack) -> NoMatches {
        self.told().no_matches.get(&lane).cloned().unwrap_or_default()
    }

    fn is_menu_open(&self) -> bool {
        self.told().is_menu_open
    }

    fn told(&self) -> MutexGuard<'_, Told> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The filters of a timeline.
pub(crate) struct LaneFilters {
    lanes: Lanes,
    given: Given,
    known: Known,
    reads: Reads,
    field: Option<Field>,
    /// What waits to be sent.
    changes: Vec<Change>,
    sent: Started<()>,
    /// What a notice is headed if the change on its way is refused.
    sent_title: &'static str,
    /// What the lane of the change on its way shows until it is made.
    sent_tried: Option<TriedFilter>,
    /// What the matches told to the open menu were looked for by; `None` while none is open.
    looked_for: Option<LookedFor>,
    /// Draws the window again when more was judged.
    _news: Listening,
}

impl LaneFilters {
    /// Those of the session of `commands`; `wake` draws the window again.
    pub(crate) fn new(commands: &Commands, wake: Wake) -> Self {
        Self {
            lanes: Lanes::default(),
            given: Given::default(),
            known: Known::default(),
            reads: Reads::default(),
            field: None,
            changes: Vec::new(),
            sent: Started::new(),
            sent_title: NOT_CHANGED,
            sent_tried: None,
            looked_for: None,
            _news: commands.on_filters(wake),
        }
    }

    /// The entries `rest` of a lane's menu and those of its filter.
    pub(crate) fn on_lanes(&self, commands: Commands, rest: Option<LaneActions>) -> LaneActions {
        entries::on_lanes((self.known.clone(), self.lanes.clone()), commands, rest)
    }

    /// Gives `timeline` what was judged so far, and has judged what `view` shows first. Call it before the timeline draws.
    pub(crate) fn follow(&mut self, ctx: &egui::Context, commands: &Commands, (timeline, view): (&mut Timeline, &ViewState)) {
        if self.field.as_mut().is_some_and(|field| field.leaves(ctx)) {
            self.close();
        }
        let states = commands.lane_filters().into_iter();
        let mut lanes: Vec<Lane> = states.map(|(track, state)| Lane { track, state, is_refused: false }).collect();
        self.given.give(timeline, &lanes);
        for lane in &mut lanes {
            match self.given.shown(timeline, lane) {
                Shown::Dims => {}
                Shown::Refused => lane.is_refused = true,
                Shown::Renumbered => again(commands, lane),
            }
        }
        if lanes.iter().any(|lane| lane.state.result.as_ref().is_none_or(|result| !result.counts.is_final()))
            && let Ok(shown) = view.window().visible(view.clock())
        {
            commands.filters_look_first(&(shown.start()..shown.end()));
        }
        self.lanes.told().lanes = lanes;
    }

    /// Closes the field and has the session keep what its lane shows.
    fn close(&mut self) {
        let kept = self.field.take().and_then(|mut field| field.kept());
        self.changes.extend(kept);
    }

    /// Looks for the matches to go to as a menu opens, and again where the cursor or the filters changed under it.
    fn look_for_matches(&mut self, ctx: &egui::Context, (timeline, view): (&mut Timeline, &ViewState)) {
        let is_open = egui::Popup::is_any_open(ctx);
        let by: Option<LookedFor> = is_open.then(|| {
            let told = self.lanes.told();
            let is_final = |lane: &Lane| lane.state.result.as_ref().is_some_and(|result| result.counts.is_final());
            let lanes = told.lanes.iter().map(|lane| (lane.track, Arc::clone(&lane.state.text), is_final(lane)));
            (view.cursor(), lanes.collect())
        });
        if by == self.looked_for {
            return;
        }
        let no_matches = if is_open {
            self.given.no_matches(timeline, view)
        } else {
            BTreeMap::new()
        };
        self.looked_for = by;
        if is_open && !self.lanes.is_menu_open() {
            self.known.retry();
        }
        let mut told = self.lanes.told();
        told.is_menu_open = is_open;
        told.no_matches = no_matches;
        drop(told);
        // the menu was drawn before this was known
        ctx.request_repaint();
    }

    /// Whether no lane has a filter, so no head says anything of one.
    pub(crate) fn is_empty(&self) -> bool {
        self.lanes.told().lanes.is_empty()
    }

    /// Adds the filter of `track` to `ui`, the row of its head; the entry of the lane's menu that a click stands for.
    pub(crate) fn chip(&self, track: LaneTrack, ui: &mut egui::Ui) -> Option<LaneActionChosen> {
        let id = chip::show(&self.lanes.of(track)?, ui)?;
        Some(LaneActionChosen { track, id: id.to_owned() })
    }

    /// Does what was `chosen` where it is of a filter; else gives it back. Call it after the timeline drew.
    pub(crate) fn chosen(
        &mut self,
        ctx: &egui::Context,
        (commands, timeline, view): (&Commands, &mut Timeline, &mut ViewState),
        chosen: Option<LaneActionChosen>,
    ) -> Option<LaneActionChosen> {
        self.look_for_matches(ctx, (&mut *timeline, &*view));
        let Some(asked) = chosen.as_ref().and_then(|chosen| entries::read_id(&chosen.id)) else {
            return chosen;
        };
        let lane = chosen?.track;
        let refused = match asked {
            Asked::Edit(goal) => {
                self.edit(lane, goal);
                Ok(())
            }
            Asked::Jump(to) => given::jump((timeline, view), lane, to),
            Asked::Keep => self.keep(commands, lane),
            Asked::Off => {
                self.take_off(lane);
                Ok(())
            }
        };
        if let Err(why) = refused {
            let title = if asked == Asked::Keep { NO_TRACK } else { "No match to go to" };
            sw_panels::notice::raise(ctx, title, why);
        }
        ctx.request_repaint();
        None
    }

    fn take_off(&mut self, lane: LaneTrack) {
        let change = match self.field.as_mut().filter(|field| field.lane == lane) {
            Some(field) => field.cleared(),
            None => Call::Clear(lane.track).into(),
        };
        self.close();
        self.changes.push(change);
    }

    fn edit(&mut self, lane: LaneTrack, goal: Goal) {
        self.close();
        self.known.again(lane.track);
        let filter = self.lanes.of(lane).filter(|_| goal == Goal::Dim);
        let text = filter.map(|filter| filter.state.text.to_string()).unwrap_or_default();
        self.field = Some(Field::new((lane, goal), text));
    }

    /// Has the matches of `lane` kept on a track of their own.
    fn keep(&mut self, commands: &Commands, lane: LaneTrack) -> Result<(), String> {
        let gone = || "the lane has no filter any more".to_owned();
        let filter = self.lanes.of(lane).ok_or_else(gone)?;
        self.make_track(commands, (lane, Goal::Dim), &filter.state.text)
    }

    /// Has a track made of what `text` matches on `lane`, by the fields the lane offers for `goal`.
    fn make_track(&mut self, commands: &Commands, (lane, goal): (LaneTrack, Goal), text: &str) -> Result<(), String> {
        let Some(Ok(offered)) = self.known.of(lane.track, goal) else {
            return Err("the fields of the lane are not read".to_owned());
        };
        let keep = commands.filter_as_track(&offered.fields, text)?;
        let store = commands.captures().store().clone();
        let input = match goal {
            Goal::Dim => sw_chart_tracks::lane_of(&store, lane.track),
            Goal::Track => sw_jobs::rate::events_of(&store, lane.track),
        };
        let input = input.ok_or("the lane is there no more")?;
        let settings = calls::settings(keep).ok_or("the filter is longer than a track of matches takes")?;
        self.changes.push(Call::Keep(input, settings).into());
        Ok(())
    }

    /// Draws the open field under the head of its lane on `timeline`, within the lanes' area `lanes`.
    pub(crate) fn show(&mut self, ui: &egui::Ui, commands: &Commands, (timeline, lanes): (&Timeline, egui::Rect)) {
        let Some(field) = &mut self.field else { return };
        let answer = self.known.of(field.lane.track, field.goal);
        let head = timeline.head_rect(field.lane);
        let within = head.map_or(lanes, |head| lanes.union(head));
        let place = Place {
            at: head.map_or(lanes.left_top(), |head| head.left_bottom()),
            within,
        };
        let asks = field.show(ui, (commands, answer.as_ref()), &place);
        let of = (field.lane, field.goal);
        self.changes.extend(asks.change);
        if asks.is_over {
            self.field = None;
        }
        if let Some(Err(why)) = asks.track.map(|text| self.make_track(commands, of, &text)) {
            sw_panels::notice::raise(ui.ctx(), NO_TRACK, why);
        }
    }

    /// Sends what waits over `api`, takes the answers and what was read; never blocks.
    pub(crate) fn send(&mut self, ctx: &egui::Context, api: Option<&Api>, commands: &Commands) {
        let Some(api) = api else {
            if !std::mem::take(&mut self.changes).is_empty() {
                self.refuse(ctx, (NOT_CHANGED, NO_SESSION.to_owned()));
            }
            return;
        };
        self.known.follow(&mut self.reads, (api, commands));
        // one after the other: a text typed later must not be overtaken by the one before it
        if self.sent.is_empty() && !self.changes.is_empty() {
            let Change { call, tried } = self.changes.remove(0);
            // one that was only tried ends with the try
            if matches!(call, Call::Clear(track) if !commands.keeps_filter(track)) {
                ctx.request_repaint();
                return;
            }
            self.sent_title = if matches!(call, Call::Keep(..)) { NO_TRACK } else { NOT_CHANGED };
            self.sent_tried = tried;
            let started = self
                .sent
                .start(|| sw_panels::spawn(api, "timeline.lane_filter", |caller| calls::send(caller, call)));
            if let Err(full) = started {
                self.sent_tried = None;
                self.refuse(ctx, (self.sent_title, full.to_string()));
            }
        }
        let answers = self.sent.poll();
        if !answers.is_empty() {
            self.sent_tried = None;
        }
        for why in answers.into_iter().filter_map(Result::err) {
            self.refuse(ctx, (self.sent_title, why.to_string()));
        }
        if !self.changes.is_empty() {
            ctx.request_repaint();
        }
    }

    /// Says `why` a change was not made: in the field of the filter, or in a notice headed `title` where none is open.
    fn refuse(&mut self, ctx: &egui::Context, (title, why): (&'static str, String)) {
        match self.field.as_mut().filter(|field| title == NOT_CHANGED && field.goal == Goal::Dim) {
            Some(field) => field.refuse(why),
            None => sw_panels::notice::raise(ctx, title, why),
        }
        ctx.request_repaint();
    }
}

/// Has the items of `lane` judged again whose numbers are not final, once what was asked before is done: some have other numbers
/// since.
fn again(commands: &Commands, lane: &Lane) {
    if !lane.state.result.as_ref().is_some_and(|result| result.counts.is_final()) {
        return;
    }
    for run in sw_jobs::runs_over(commands.captures().store(), lane.track) {
        commands.filter_again((lane.track, run), Again::Open);
    }
}
