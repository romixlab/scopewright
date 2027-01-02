//! The keep rules of the tracks (REC-27): a dialog from a lane's menu sets how much of a recorded track is held and what of it is kept
//! longer, and the lane's head shows that a rule is there and how it stands. What went draws as a hole of the timeline.

mod calls;
mod dialog;
mod form;
mod sign;

use calls::Call;
use dialog::{Dialog, Went};
use egui::{Context, Ui};
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use sw_api::sw_session_api::{KeepRuleInfoOwned, KeepWorks};
use sw_api_types::TrackId;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::Commands;
use sw_panels::{Api, Started};

/// The entry that opens the dialog; the sign on the lane's head does the same.
const EDIT: &str = "keep_rule.edit";
/// What the entry is called.
const LABEL: &str = "Keep rule...";
/// What a notice of a change not made is headed.
const NOT_CHANGED: &str = "The keep rule did not change";
/// How often the state is read again: it counts what a recording holds.
const READ_EVERY: Duration = Duration::from_millis(500);

const COMPARED: &str = "The lane is of a compared project: set the rule in its own window";

/// The rules there are, shared with the menus that the timeline draws.
#[derive(Debug, Clone, Default)]
struct Rules(Arc<Mutex<Held>>);

/// What the menus are told.
#[derive(Debug, Default)]
struct Held {
    infos: Vec<KeepRuleInfoOwned>,
    /// Why tracks take no rule, as asked since the rules were read: every head asks for its entries with every frame.
    offs: BTreeMap<TrackId, Option<&'static str>>,
}

impl Rules {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The rule of `lane`; a compared project's lane has none here.
    fn of(&self, lane: LaneTrack) -> Option<KeepRuleInfoOwned> {
        if lane.project.is_some() {
            return None;
        }
        self.held().infos.iter().find(|info| info.track == lane.track).cloned()
    }

    /// Why `lane` takes no rule.
    fn off(&self, commands: &Commands, lane: LaneTrack) -> Option<&'static str> {
        if lane.project.is_some() {
            return Some(COMPARED);
        }
        if let Some(known) = self.held().offs.get(&lane.track) {
            return *known;
        }
        let off = commands.no_keep_rule(lane.track);
        self.held().offs.insert(lane.track, off);
        off
    }
}

/// The keep rules of a timeline.
pub(crate) struct KeepRules {
    rules: Rules,
    /// When they were read, on egui's clock, and the version of the project then.
    read: Option<(Duration, u64)>,
    dialog: Option<Dialog>,
    /// What waits to be sent.
    change: Option<Call>,
    sent: Started<()>,
}

impl KeepRules {
    pub(crate) fn new() -> Self {
        Self {
            rules: Rules::default(),
            read: None,
            dialog: None,
            change: None,
            sent: Started::new(),
        }
    }

    /// The entries `rest` of a lane's menu and the one of its keep rule.
    pub(crate) fn on_lanes(&self, commands: Commands, rest: Option<LaneActions>) -> LaneActions {
        let rules = self.rules.clone();
        Box::new(move |lane| {
            let mut entries = rest.as_ref().map(|rest| rest(lane)).unwrap_or_default();
            entries.push(entry(rules.of(lane).as_ref(), rules.off(&commands, lane)));
            entries
        })
    }

    /// Reads the rules and how they stand, where that is due. Call it before the timeline draws.
    pub(crate) fn follow(&mut self, ctx: &Context, commands: &Commands) {
        let now = Duration::from_secs_f64(ctx.input(|input| input.time).max(0.0));
        let version = commands.captures().store().project().version();
        let is_due = self.read.is_none_or(|(at, of)| of != version || now.saturating_sub(at) >= READ_EVERY);
        if is_due {
            let infos = commands.keep_rules();
            *self.rules.held() = Held { infos, offs: BTreeMap::new() };
            self.read = Some((now, version));
            if let Some(dialog) = &mut self.dialog {
                dialog.read_by(commands.keep_readers(dialog.track), commands.captures().lies_in_file());
            }
        }
        if self.rules.held().infos.iter().any(|info| info.works == KeepWorks::Now) {
            ctx.request_repaint_after(READ_EVERY);
        }
    }

    /// Whether no track has a rule, so no head says anything of one.
    pub(crate) fn is_empty(&self) -> bool {
        self.rules.held().infos.is_empty()
    }

    /// Adds the sign of the rule of `track` to `ui`, the row of its head; the entry of the lane's menu that a click stands for. A rule
    /// at work has the sign of the timeline itself, so none is added here.
    pub(crate) fn sign(&self, track: LaneTrack, ui: &mut Ui) -> Option<LaneActionChosen> {
        let info = self.rules.of(track).filter(|info| info.works != KeepWorks::Now)?;
        sign::show(&info, ui).then(|| LaneActionChosen { track, id: EDIT.to_owned() })
    }

    /// Opens the dialog where that was `chosen`; else gives it back. Call it after the timeline drew.
    pub(crate) fn chosen(&mut self, ctx: &Context, commands: &Commands, chosen: Option<LaneActionChosen>) -> Option<LaneActionChosen> {
        if chosen.as_ref().is_none_or(|chosen| chosen.id != EDIT) {
            return chosen;
        }
        let lane = chosen?.track;
        let name = commands.track_label(lane.track).unwrap_or_else(|| "the track".to_owned());
        let rule = self.rules.of(lane).map(|info| info.rule);
        let mut dialog = Dialog::new((lane.track, name), rule, commands.decoded_tracks());
        dialog.read_by(commands.keep_readers(lane.track), commands.captures().lies_in_file());
        self.dialog = Some(dialog);
        ctx.request_repaint();
        None
    }

    /// Draws the dialog while it is open.
    pub(crate) fn show(&mut self, ctx: &Context) {
        let Some(dialog) = &mut self.dialog else { return };
        let info = self.rules.held().infos.iter().find(|info| info.track == dialog.track).cloned();
        match dialog.show(ctx, info.as_ref(), !self.sent.is_empty() || self.change.is_some()) {
            Went::On => {}
            Went::Closed => self.dialog = None,
            Went::Asked(call) => {
                self.change = Some(call);
                ctx.request_repaint();
            }
        }
    }

    /// Sends what waits over `api` and takes the answer; never blocks.
    pub(crate) fn send(&mut self, ctx: &Context, api: Option<&Api>) {
        if let Some(call) = self.change.take() {
            let started = match api {
                Some(api) => {
                    let start = || sw_panels::spawn(api, "timeline.keep_rule", |caller| calls::send(caller, call));
                    self.sent.start(start).map_err(|full| full.to_string())
                }
                None => Err("No session answers here".to_owned()),
            };
            if let Err(why) = started {
                self.refuse(ctx, why);
            }
        }
        for answer in self.sent.poll() {
            match answer {
                Ok(()) => {
                    self.dialog = None;
                    self.read = None;
                }
                Err(why) => self.refuse(ctx, why.to_string()),
            }
            ctx.request_repaint();
        }
    }

    /// Says `why` a change was not made: in the dialog, or in a notice where it was closed meanwhile.
    fn refuse(&mut self, ctx: &Context, why: String) {
        match &mut self.dialog {
            Some(dialog) => dialog.refuse(why),
            None => sw_panels::notice::raise(ctx, NOT_CHANGED, why),
        }
    }
}

/// The entry of a lane with the rule `info`, `off` for that reason.
fn entry(info: Option<&KeepRuleInfoOwned>, off: Option<&str>) -> LaneAction {
    let hover = match info {
        Some(info) => format!("Changes or takes off the rule of this track: {}", form::brief(&info.rule)),
        None => "Lets go of the old data of this track while it records, and keeps it around errors. Off until you set it".to_owned(),
    };
    LaneAction {
        id: EDIT.to_owned(),
        label: LABEL.to_owned(),
        hover,
        // a rule that is there can always be taken off
        off: off.filter(|_| info.is_none()).map(str::to_owned),
        ..LaneAction::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> KeepRuleInfoOwned {
        KeepRuleInfoOwned {
            track: TrackId(1),
            rule: form::first(),
            works: KeepWorks::NextRecording,
            held: None,
        }
    }

    #[test]
    fn the_entry_says_why_it_is_off_but_never_hides_a_rule_there_is() {
        assert_eq!(entry(None, Some("computed")).off.as_deref(), Some("computed"));
        assert_eq!(entry(None, None).off, None);
        let set = entry(Some(&info()), Some("computed"));
        assert_eq!(set.off, None);
        assert!(set.hover.contains("newest 60 s"), "{}", set.hover);
    }
}
