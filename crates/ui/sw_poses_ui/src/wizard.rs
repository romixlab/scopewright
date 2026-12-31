//! The wizard that finds what moves a joint (FILE-33): it asks for a move of that joint there and back, watches the tracks
//! meanwhile or takes a marked piece of a recording, and proposes the binding.
//!
//! It only reads. The person moves the joint by hand, and nothing is bound before the person takes a proposal.

mod found;
mod ghost;

use crate::rows::{Moves, Row};
use crate::words;
use egui::{Context, DragValue, RichText, Ui};
pub(crate) use ghost::Ghost;
use ghost::{Proposed, target};
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_poses_api::Poses as _;
use sw_api_types::{SessionId, SessionTime, TimeRange};
use sw_commands::{Commands, Posed};
use sw_panels::{Api, Failed};
use sw_poses::moment::Moment;
use sw_poses_api::{JointBindingOwned, MoveFoundOwned, MoveKnown, MoveWantedOwned, OtherWhy, PoseAmount, PoseUnit};
use sw_robot::{Kind, Robot};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Millis, Nanos};

/// How long the joint is held still first, to tell its noise.
const STILL: Nanos<i64> = Nanos::new(1_000_000_000);
/// How often the tracks are looked at while the joint is moved.
const LOOK_EVERY: Nanos<i64> = Nanos::new(500_000_000);
/// How often the wizard is drawn while it waits for the person.
const FRAME: Millis<u32> = Millis::new(100);
/// The widest range a move is typed in.
const NUMBER_MOST: f64 = 1e6;

/// What the calls of the wizard go through.
#[derive(Clone)]
pub(crate) struct Reads {
    pub(crate) api: Api,
    pub(crate) commands: Commands,
    /// The name of the pose set.
    pub(crate) set: String,
    pub(crate) project: SessionId,
}

/// The move as the person fills it in, in degrees or millimetres.
struct Form {
    joint: String,
    slides: bool,
    by: f64,
    stood: f64,
    known: MoveKnown,
    /// 0 where the person does not know them.
    counts: u32,
}

/// Where the wizard is.
enum Step {
    /// The person says which move it will be.
    Form,
    /// The joint is held still since then.
    Still {
        since: SessionTime,
    },
    /// The person moves it. `watched` is what the tracks say so far, looked at last at `looked`.
    Moving {
        still: TimeRange,
        looked: SessionTime,
        watched: Option<MoveFoundOwned>,
    },
    /// The move is over and is being read.
    Looking,
    /// What was found, and the proposal that is chosen.
    Found {
        found: MoveFoundOwned,
        proposed: Option<Proposed>,
    },
    Failed(String),
}

/// A search on its way.
struct Search {
    /// Whether the move is over, so that its answer is the one to propose.
    is_last: bool,
    answer: Promise<MoveFoundOwned, Failed>,
}

/// What the person ends the wizard with.
pub(crate) enum Done {
    /// The binding is taken.
    Take(JointBindingOwned),
    /// Nothing is bound.
    Close,
}

/// The wizard on one joint.
pub(crate) struct Wizard {
    reads: Reads,
    form: Form,
    step: Step,
    search: Option<Search>,
}

/// How far a joint of this kind is moved, and from where, as a first guess: a quarter turn or 100 mm, within its limits.
fn guess(kind: Kind) -> (f64, f64) {
    let (from, to, whole) = match kind {
        Kind::Turning { range, .. } => (range.from.get().to_degrees(), range.to.get().to_degrees(), 90.0),
        Kind::Sliding { range: Some(range), .. } => (range.from.get() * 1e3, range.to.get() * 1e3, 100.0),
        Kind::Sliding { range: None, .. } => return (100.0, 0.0),
        _ => return (90.0, 0.0),
    };
    let stood = 0.0_f64.max(from).min(to);
    let (up, down) = (to - stood, stood - from);
    let by = if up >= whole || up >= down {
        up.min(whole)
    } else {
        -down.min(whole)
    };
    let by = by.round();
    (if by == 0.0 { whole } else { by }, stood)
}

impl Form {
    fn new(robot: &Robot, row: &Row) -> Option<Self> {
        let joint = robot.joints().iter().find(|joint| joint.name.as_deref() == Some(row.name.as_str()))?;
        let (by, stood) = guess(joint.kind);
        Some(Self {
            joint: row.name.clone(),
            slides: row.moves == Moves::Slides,
            by,
            stood,
            known: MoveKnown::About,
            counts: row.binding.as_ref().and_then(|bound| bound.counts_per_turn).map_or(0, |counts| counts.get()),
        })
    }

    const fn unit(&self) -> PoseUnit {
        if self.slides { PoseUnit::Millimetre } else { PoseUnit::Degree }
    }

    /// The move as a command takes it.
    fn wanted(&self, moved: TimeRange, still: Option<TimeRange>) -> Result<MoveWantedOwned, Failed> {
        let unit = self.unit();
        Ok(MoveWantedOwned {
            joint: MaxLen::new(self.joint.clone()).map_err(|why| Failed::new(why.to_string()))?,
            moved,
            still,
            by: PoseAmount { number: self.by, unit },
            known: self.known,
            stood: PoseAmount { number: self.stood, unit },
            counts_per_turn: (self.counts > 0).then_some(Count::new(self.counts)),
        })
    }

    /// The move in words: `by about 90°`.
    fn told(&self) -> String {
        let about = if self.known == MoveKnown::About { "about " } else { "" };
        format!("by {about}{}", words::with_unit(self.by, self.unit()))
    }
}

/// `span` after `at`.
fn after(at: SessionTime, span: Nanos<i64>) -> SessionTime {
    SessionTime::new(Nanos::new(at.raw().get().saturating_add(span.get())))
}

impl Wizard {
    /// The wizard on the joint of `row`; `None` where the robot does not have it.
    pub(crate) fn new(reads: Reads, robot: &Robot, row: &Row) -> Option<Self> {
        Some(Self {
            reads,
            form: Form::new(robot, row)?,
            step: Step::Form,
            search: None,
        })
    }

    pub(crate) const fn project(&self) -> SessionId {
        self.reads.project
    }

    /// Takes what came since the last frame, and looks at the tracks where it is time to.
    pub(crate) fn follow(&mut self, ctx: &Context, posed: &Arc<Posed>, head: Option<SessionTime>) {
        self.take(posed);
        let now = self.reads.commands.now();
        match &mut self.step {
            Step::Still { since } => {
                let since = *since;
                if now >= after(since, STILL)
                    && let Ok(still) = TimeRange::new(since, now)
                {
                    self.step = Step::Moving { still, looked: now, watched: None };
                }
                ctx.request_repaint_after(FRAME.into());
            }
            Step::Moving { still, looked, .. } => {
                let still = *still;
                if self.search.is_none() && now >= after(*looked, LOOK_EVERY) {
                    *looked = now;
                    self.look((still.start, now), Some(still), false);
                }
                ctx.request_repaint_after(FRAME.into());
            }
            Step::Found { proposed: Some(proposed), .. } => proposed.follow(&self.reads, head),
            Step::Form | Step::Looking | Step::Found { .. } | Step::Failed(_) => {}
        }
    }

    /// Takes the answer of the search.
    fn take(&mut self, posed: &Arc<Posed>) {
        let Some(mut search) = self.search.take() else { return };
        if search.answer.is_waiting() {
            self.search = Some(search);
            return;
        }
        match search.answer.take() {
            Some(Ok(found)) if search.is_last => {
                let proposed = found.proposals.first().and_then(|first| Proposed::new(posed, 0, first));
                self.step = Step::Found { found, proposed };
            }
            Some(Ok(found)) => {
                if let Step::Moving { watched, .. } = &mut self.step {
                    *watched = Some(found);
                }
            }
            Some(Err(why)) => self.step = Step::Failed(why.to_string()),
            None => {}
        }
    }

    /// Searches the tracks from `start` to `end`. It takes the place of a search on its way.
    fn look(&mut self, (start, end): (SessionTime, SessionTime), still: Option<TimeRange>, is_last: bool) {
        let wanted = TimeRange::new(start, end).map_err(|why| Failed::new(why.to_string()));
        let wanted = match wanted.and_then(|moved| self.form.wanted(moved, still)) {
            Ok(wanted) => wanted,
            Err(why) => {
                self.step = Step::Failed(why.to_string());
                return;
            }
        };
        let set = self.reads.set.clone();
        let call = move |caller: Caller| {
            let (set, wanted) = (set.clone(), wanted.clone());
            async move {
                let set = MaxLen::new(set).map_err(|why| Failed::new(why.to_string()))?;
                caller.poses().find(&caller.cx(), set, wanted).await.map_err(Failed::from)
            }
        };
        let answer = sw_panels::run(&self.reads.api, Spec::read("poses.find"), call);
        self.search = Some(Search { is_last, answer });
    }

    /// The robot as the wizard means it: moved as the person is asked to move it, or as the chosen proposal has it.
    pub(crate) fn ghost(&self, robot: &Robot, moment: Option<&Moment>) -> Option<Ghost> {
        match &self.step {
            Step::Form | Step::Still { .. } | Step::Moving { .. } => {
                let to = PoseAmount { number: self.form.stood + self.form.by, unit: self.form.unit() };
                target(robot, moment, (&self.form.joint, to))
            }
            Step::Found { proposed: Some(proposed), .. } => proposed.ghost(),
            Step::Found { .. } | Step::Looking | Step::Failed(_) => None,
        }
    }

    /// The joint it is about.
    pub(crate) fn joint(&self) -> &str {
        &self.form.joint
    }

    /// Draws the step it is at; what the person ended it with.
    pub(crate) fn ui(&mut self, ui: &mut Ui, posed: &Arc<Posed>) -> Option<Done> {
        let joint = sw_panels::shown(&self.form.joint);
        ui.label(RichText::new(format!("Find what moves {joint}")).strong());
        ui.muted_label("This only reads and never moves a motor. Switch the motors off and move the joint by hand.");
        ui.separator();
        let mut done = None;
        match &mut self.step {
            Step::Form => self.form_ui(ui),
            Step::Still { .. } => {
                ui.label(format!("Hold {joint} still for a second."));
            }
            Step::Moving { still, watched, .. } => {
                let still = *still;
                let verb = if self.form.slides { "Slide" } else { "Turn" };
                let told = self.form.told();
                ui.label(format!("{verb} {joint} {told} the way the ghost shows, hold it, then bring it back."));
                watching(ui, watched.as_ref());
                let back = ActionButton::new("It is back", "Ends the move and looks for the tracks that went there and back with it");
                if ui.add(back.primary()).clicked() {
                    self.step = Step::Looking;
                    self.look((still.start, self.reads.commands.now()), Some(still), true);
                }
            }
            Step::Looking => {
                ui.muted_label("Looking for the tracks that moved.");
            }
            Step::Found { found, proposed } => done = found::ui(ui, found, proposed, posed),
            Step::Failed(why) => {
                ve_theme::props::notice(ui, Tone::Crit, why.as_str());
            }
        }
        done.or_else(|| self.under(ui))
    }

    /// The buttons that go back and that end the wizard without a binding.
    fn under(&mut self, ui: &mut Ui) -> Option<Done> {
        let mut done = None;
        ui.horizontal_wrapped(|ui| {
            let at_form = matches!(self.step, Step::Form).then_some("The wizard is at its first step.");
            let again = ActionButton::new("Try again", "Goes back to the first step, to make another move");
            if ui.add(again.disabled_because(at_form)).clicked() {
                (self.step, self.search) = (Step::Form, None);
            }
            if ui.add(ActionButton::new("Refuse", "Closes the wizard. The joint stays bound as it was.")).clicked() {
                done = Some(Done::Close);
            }
        });
        done
    }

    /// The first step: which move it will be, and where to look for it.
    fn form_ui(&mut self, ui: &mut Ui) {
        ui.label("The ghost shows where the joint goes.");
        let unit = words::unit(self.form.unit());
        let field = |name: &str, about: &str, field: DragValue<'_>| {
            ui.horizontal(|ui| {
                let label = ui.label(name);
                Tip::new(name).text(about).show(ui.add(field)).labelled_by(label.id);
            });
        };
        let by = DragValue::new(&mut self.form.by)
            .speed(1.0)
            .range(-NUMBER_MOST..=NUMBER_MOST)
            .suffix(format!(" {unit}"));
        field("Move by", "How far the joint goes from where it stands. Below 0, its value falls.", by);
        let stood = DragValue::new(&mut self.form.stood)
            .speed(1.0)
            .range(-NUMBER_MOST..=NUMBER_MOST)
            .suffix(format!(" {unit}"));
        field("It stands at", "The value of the joint before the move. The zero comes from it.", stood);
        if !self.form.slides {
            let counts = DragValue::new(&mut self.form.counts).speed(16.0);
            field(
                "Encoder counts per turn",
                "For a track in counts of an encoder. 0: not known, a common encoder is taken.",
                counts,
            );
        }
        ui.horizontal(|ui| {
            ui.label("The move is");
            for (known, name, about) in [
                (MoveKnown::About, "By eye", "Within 15 %: the ratio is the common gear that fits best"),
                (
                    MoveKnown::Exactly,
                    "Measured",
                    "Within 2 %, as from one end stop to the other: another ratio is found too",
                ),
            ] {
                let button = ui.add(egui::Button::selectable(self.form.known == known, name));
                if Tip::new(name).text(about).show(button).clicked() {
                    self.form.known = known;
                }
            }
        });
        self.start_ui(ui);
    }

    /// The two ways to look for the move.
    fn start_ui(&mut self, ui: &mut Ui) {
        let no_way = (self.form.by == 0.0).then_some("Say how far the joint moves first: 0 is no move.");
        let marked = self.reads.commands.marked().filter(|marked| marked.end > marked.start);
        ui.horizontal_wrapped(|ui| {
            let live = ActionButton::new("Start", "Watches the tracks that are recorded now while you move the joint");
            if ui.add(live.primary().disabled_because(no_way)).clicked() {
                self.step = Step::Still { since: self.reads.commands.now() };
            }
            let unmarked = marked.is_none().then_some("Mark the piece of the timeline with the move first: drag over it.");
            let piece = ActionButton::new("Use the marked piece", "Looks for the move in the piece marked on the timeline");
            let clicked = ui.add(piece.disabled_because(no_way.or(unmarked))).clicked();
            if let Some(marked) = marked.filter(|_| clicked) {
                self.step = Step::Looking;
                self.look((marked.start, marked.end), None, true);
            }
        });
    }
}

/// Which numbers change while the joint is moved.
fn watching(ui: &mut Ui, watched: Option<&MoveFoundOwned>) {
    let Some(found) = watched else {
        ui.muted_label("Nothing moves yet.");
        return;
    };
    if found.looked_at.get() == 0 {
        ve_theme::props::notice(ui, Tone::Warn, "No track is recorded now. Start the recording, then try again.");
        return;
    }
    let away = found.others.iter().filter(|other| other.why == OtherWhy::StayedAway);
    let away: Vec<String> = away.map(|other| crate::rows::source_text(&other.source, &other.number)).collect();
    let back = found.proposals.iter().map(|one| crate::rows::source_text(&one.binding.source, &one.binding.number));
    let back: Vec<String> = back.collect();
    if away.is_empty() && back.is_empty() {
        ui.muted_label("Nothing moves yet.");
    }
    if !away.is_empty() {
        ui.label(format!("Moves now: {}", away.join(", ")));
    }
    if !back.is_empty() {
        ui.label(format!("Went there and back: {}", back.join(", ")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_poses::fixtures::SHOWN_ARM_FILE;
    use sw_robot::{FilePath, MemoryFolder};

    #[test]
    fn a_move_starts_within_the_limits_of_the_joint() {
        let mut folder = MemoryFolder::new(None);
        let file = FilePath::new("arm.urdf").expect("a path");
        let narrow = SHOWN_ARM_FILE.replace("lower=\"0\" upper=\"0.4\"", "lower=\"-0.03\" upper=\"0.01\"");
        folder.put(file.clone(), narrow.into_bytes());
        let robot = sw_robot::read(&folder, &file).expect("a robot").robot;
        let of = |name: &str| {
            let joint = robot.joints().iter().find(|joint| joint.name.as_deref() == Some(name));
            guess(joint.expect("a joint").kind)
        };
        assert_eq!(of("shoulder"), (90.0, 0.0));
        assert_eq!(of("elbow"), (90.0, 0.0));
        assert_eq!(of("lift"), (-30.0, 0.0), "there is more room below");
    }
}
