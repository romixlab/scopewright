//! The filters of the lanes (TL-380): what matches shows as it is, the rest of the lane is dimmed. The session keeps the texts and
//! judges the items; here the timeline is given the results, and the person sets, reads and takes off a filter.

mod calls;
mod chip;
mod entries;
mod field;
mod given;
mod known;

use calls::Call;
use entries::Asked;
use eventfull_timeline::widget::{LaneActionChosen, LaneActions, Timeline};
use eventfull_view::ViewState;
use field::{Field, Place};
use given::{Given, Shown};
use known::{Known, Reads};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::TrackId;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::{Commands, Listening, Wake};
use sw_lane_filter::LaneState;
use sw_panels::{Api, Started};

/// What a notice of a change not made is headed.
const NOT_CHANGED: &str = "The filter of the lane did not change";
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
struct Lanes(Arc<Mutex<Vec<Lane>>>);

impl Lanes {
    /// The filter of `lane`; a compared project's lane has none here.
    fn of(&self, lane: LaneTrack) -> Option<Lane> {
        if lane.project.is_some() {
            return None;
        }
        self.all().iter().find(|filter| filter.track == lane.track).cloned()
    }

    fn all(&self) -> std::sync::MutexGuard<'_, Vec<Lane>> {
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
    calls: Vec<Call>,
    sent: Started<()>,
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
            calls: Vec::new(),
            sent: Started::new(),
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
            self.field = None;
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
        *self.lanes.all() = lanes;
    }

    /// Whether no lane has a filter, so no head says anything of one.
    pub(crate) fn is_empty(&self) -> bool {
        self.lanes.all().is_empty()
    }

    /// Adds the filter of `track` to `ui`, the row of its head; the entry of the lane's menu that a click stands for.
    pub(crate) fn chip(&self, track: LaneTrack, ui: &mut egui::Ui) -> Option<LaneActionChosen> {
        let id = chip::show(&self.lanes.of(track)?, ui)?;
        Some(LaneActionChosen { track, id: id.to_owned() })
    }

    /// Does what was `chosen` where it is of a filter; else gives it back.
    pub(crate) fn chosen(
        &mut self,
        ctx: &egui::Context,
        (commands, timeline): (&Commands, &mut Timeline),
        chosen: Option<LaneActionChosen>,
    ) -> Option<LaneActionChosen> {
        let Some(asked) = chosen.as_ref().and_then(|chosen| entries::read_id(&chosen.id)) else {
            return chosen;
        };
        let lane = chosen?.track;
        let refused = match asked {
            Asked::Edit => {
                self.edit(lane);
                Ok(())
            }
            Asked::Jump(to) => given::jump(timeline, lane, to),
            Asked::Keep => self.keep(commands, lane),
            Asked::Off => {
                self.field = None;
                self.calls.push(Call::Clear(lane.track));
                Ok(())
            }
        };
        if let Err(why) = refused {
            let title = if asked == Asked::Keep {
                "No track was made"
            } else {
                "No match to go to"
            };
            sw_panels::notice::raise(ctx, title, why);
        }
        ctx.request_repaint();
        None
    }

    fn edit(&mut self, lane: LaneTrack) {
        self.known.again(lane.track);
        let text = self.lanes.of(lane).map(|filter| filter.state.text.to_string()).unwrap_or_default();
        self.field = Some(Field::new(lane, text));
    }

    /// Has the matches of `lane` kept on a track of their own.
    fn keep(&mut self, commands: &Commands, lane: LaneTrack) -> Result<(), String> {
        let gone = || "the lane has no filter any more".to_owned();
        let filter = self.lanes.of(lane).ok_or_else(gone)?;
        let Some(Ok(offered)) = self.known.of(lane.track) else {
            return Err("the fields of the lane are not read".to_owned());
        };
        let keep = commands.filter_as_track(&offered.fields, &filter.state.text)?;
        let input = sw_chart_tracks::lane_of(commands.captures().store(), lane.track).ok_or_else(gone)?;
        let settings = calls::settings(keep).ok_or("the filter is longer than a track of matches takes")?;
        self.calls.push(Call::Keep(input, settings));
        Ok(())
    }

    /// Draws the open field under the head of its lane on `timeline`, within the lanes' area `lanes`.
    pub(crate) fn show(&mut self, ui: &egui::Ui, commands: &Commands, (timeline, lanes): (&Timeline, egui::Rect)) {
        let Some(field) = &mut self.field else { return };
        let answer = self.known.of(field.lane.track);
        let head = timeline.head_rect(field.lane);
        let within = head.map_or(lanes, |head| lanes.union(head));
        let place = Place {
            at: head.map_or(lanes.left_top(), |head| head.left_bottom()),
            within,
        };
        let asks = field.show(ui, (commands, answer.as_ref()), &place);
        self.calls.extend(asks.call);
        if asks.is_over {
            self.field = None;
        }
    }

    /// Sends what waits over `api`, takes the answers and what was read; never blocks.
    pub(crate) fn send(&mut self, ctx: &egui::Context, api: Option<&Api>, commands: &Commands) {
        let Some(api) = api else {
            if !std::mem::take(&mut self.calls).is_empty() {
                self.refuse(ctx, NO_SESSION.to_owned());
            }
            return;
        };
        self.known.follow(&mut self.reads, (api, commands));
        // one after the other: a text typed later must not be overtaken by the one before it
        if self.sent.is_empty() && !self.calls.is_empty() {
            let call = self.calls.remove(0);
            let started = self
                .sent
                .start(|| sw_panels::spawn(api, "timeline.lane_filter", |caller| calls::send(caller, call)));
            if let Err(full) = started {
                self.refuse(ctx, full.to_string());
            }
        }
        for why in self.sent.poll().into_iter().filter_map(Result::err) {
            self.refuse(ctx, why.to_string());
        }
        if !self.calls.is_empty() {
            ctx.request_repaint();
        }
    }

    /// Says `why` a change was not made: in the field, or in a notice where none is open.
    fn refuse(&mut self, ctx: &egui::Context, why: String) {
        match &mut self.field {
            Some(field) => field.refuse(why),
            None => sw_panels::notice::raise(ctx, NOT_CHANGED, why),
        }
        ctx.request_repaint();
    }
}

/// Has every item of `lane` judged again, once what was asked before is done: they have other numbers since.
fn again(commands: &Commands, lane: &Lane) {
    if !lane.state.result.as_ref().is_some_and(|result| result.counts.is_final()) {
        return;
    }
    for run in sw_jobs::runs_over(commands.captures().store(), lane.track) {
        commands.filter_again((lane.track, run), 0..u64::MAX);
    }
}
