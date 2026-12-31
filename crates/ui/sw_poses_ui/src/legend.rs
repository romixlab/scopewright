//! The legend under the robot (FILE-35): which of the two robots is which, what they are compared by, the joints furthest off, and
//! the buttons that go to the largest error.

use crate::ghosts::Ghosts;
use crate::model::Model;
use crate::picking::Picking;
use crate::rows::{Moves, Row};
use crate::words;
use crate::worst::Among;
use egui::{Color32, Sense, Ui, vec2};
use sw_api_types::{SessionSpan, SessionTime};
use sw_commands::Posed;
use sw_poses::ghost::Ghost;
use sw_poses_api::{GhostOf, JointNameOwned, JointStateAt, PoseRunOwned, WorstSearchOwned};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// The side of a colour in the legend, in points.
const SWATCH: f32 = 10.0;

/// What the legend is drawn from beside the ghost.
#[derive(Clone, Copy)]
pub(crate) struct Around<'a> {
    pub(crate) model: &'a Model,
    pub(crate) picking: &'a Picking,
    /// The rows whose joints are selected.
    pub(crate) selected: &'a [usize],
    pub(crate) head: Option<SessionTime>,
}

/// How a recording is called: its name and when it began.
fn run_text(run: &PoseRunOwned) -> String {
    let start = run.start.raw();
    let side = if start < 0 { "before" } else { "after" };
    let at = format!("{} {side} the start of the project", words::span(SessionSpan::new(start)));
    match run.name.as_str() {
        "" => format!("recording that began {at}"),
        name => format!("{}, {at}", sw_panels::shown(name)),
    }
}

/// A square of `colour`, with `name` beside it.
pub(crate) fn swatch(ui: &mut Ui, (colour, name): (Color32, &str), about: &str) {
    let (at, _) = ui.allocate_exact_size(vec2(SWATCH, SWATCH), Sense::hover());
    ui.painter().rect_filled(at, 2.0, colour);
    Tip::new(name).text(about).show(ui.label(name));
}

impl Ghosts {
    /// What the second robot is, in a word or two.
    pub(crate) fn word(&self) -> String {
        match self.other() {
            Some(run) if !run.name.is_empty() => sw_panels::shown(run.name.as_str()),
            Some(_) => "other recording".to_owned(),
            None => "setpoint".to_owned(),
        }
    }

    /// Whether the person chose something to compare the robot with.
    const fn is_on(&self) -> bool {
        self.run.is_some() || self.is_setpoint
    }

    /// Draws the legend and takes the clicks in it; whether the setpoints are to be shown.
    pub(crate) fn legend(&mut self, ui: &mut Ui, around: Around<'_>) -> bool {
        for why in self.failures() {
            ve_theme::props::notice(ui, Tone::Crit, why);
        }
        ui.horizontal_wrapped(|ui| {
            self.choices(ui, around);
            self.jumps(ui, around);
        });
        if let Some(said) = &self.worst.said {
            ve_theme::props::notice(ui, Tone::Warn, said.as_str());
        }
        if self.is_on() {
            ui.horizontal_wrapped(|ui| self.names(ui, around));
        }
        self.is_setpoint
    }

    /// What the robot is compared with, to choose from.
    fn choices(&mut self, ui: &mut Ui, around: Around<'_>) {
        ui.label("Compare with");
        let none = ui.add(egui::Button::selectable(!self.is_on(), "nothing"));
        if Tip::new("Compare with nothing").text("Shows the measured robot alone").show(none).clicked() {
            (self.run, self.is_setpoint) = (None, false);
        }
        let has_setpoints = around.model.posed().is_some_and(|posed| !posed.set.setpoints.is_empty());
        let off = (!has_setpoints).then_some("no joint has a setpoint. Open a joint in the list and choose one.");
        let is_shown = self.run.is_none() && self.is_setpoint;
        let setpoint = ui.add_enabled(off.is_none(), egui::Button::selectable(is_shown, "setpoint"));
        let about = "Shows see-through where the joints are told to go, beside where they are";
        if Tip::new("Compare with the setpoint").text(about).off_because(off).show(setpoint).clicked() {
            (self.run, self.is_setpoint) = (None, true);
        }
        self.recordings(ui, around.head);
    }

    /// The menu of the recordings.
    fn recordings(&mut self, ui: &mut Ui, head: Option<SessionTime>) {
        let off = match self.runs.as_ref().map(|runs| runs.runs.len()) {
            None => Some("the recordings are being read."),
            Some(0 | 1) => Some("the project has no second recording of the tracks that move this robot."),
            Some(_) => None,
        };
        let name = if self.run.is_some() {
            "another recording (chosen)"
        } else {
            "another recording"
        };
        let menu = ui.add_enabled_ui(off.is_none(), |ui| ui.menu_button(name, |ui| self.pick_run(ui, head)));
        let menu = menu.inner;
        self.is_menu_open = menu.inner.is_some();
        let about = "Shows see-through how the same robot stood in another recording, at the same time after its start";
        Tip::new("Compare with another recording").text(about).off_because(off).show(menu.response);
    }

    fn pick_run(&mut self, ui: &mut Ui, head: Option<SessionTime>) {
        let shown = self.shown(head).map(|run| run.run);
        let Some(runs) = &self.runs else { return };
        let mut chosen = None;
        for run in runs.runs.iter() {
            let off = (shown == Some(run.run)).then_some("the playhead is in this one. Put it into the recording to compare first.");
            let text = run_text(run);
            let entry = ui.add_enabled(off.is_none(), egui::Button::selectable(self.run == Some(run.run), text.as_str()));
            let about = format!("Holds tracks of {} joints. A click compares the robot with it.", run.joints.get());
            if Tip::new(text.as_str()).text(about).off_because(off).show(entry).clicked() {
                chosen = Some(run.run);
            }
        }
        if runs.left_out.get() > 0 {
            let text = format!("Only the first {} recordings are listed, by their start.", runs.runs.len());
            ve_theme::props::notice(ui, Tone::Warn, text);
        }
        if chosen.is_some() {
            (self.run, self.is_setpoint) = (chosen, false);
            ui.close();
        }
    }

    /// Which robot is which, and how far they are apart.
    fn names(&self, ui: &mut Ui, around: Around<'_>) {
        let Some(posed) = around.model.posed() else { return };
        let against = match self.against(posed, around.head) {
            Ok(against) => against,
            Err(why) => {
                ui.muted_label(why);
                return;
            }
        };
        let tokens = Tokens::of_ui(ui);
        swatch(
            ui,
            (tokens.colors.text_muted, "solid: measured"),
            "The robot in the pose of its tracks at the playhead, in its own colours",
        );
        let about = match (against, self.other()) {
            (GhostOf::Run { .. }, Some(run)) => format!("The same robot in the {}, as long after its start", run_text(run)),
            _ => "The robot where its joints are told to go. A joint without a setpoint stands as it is measured.".to_owned(),
        };
        swatch(ui, (tokens.colors.accent_alt, &format!("see-through: {}", self.word())), &about);
        let Some(ghost) = self.ghost() else { return };
        worst(ui, ghost);
        absent(ui, (ghost, posed), against != GhostOf::Setpoint);
    }

    /// The buttons to the largest error of what is selected or shown, and the one that stops the search.
    fn jumps(&mut self, ui: &mut Ui, around: Around<'_>) {
        let (range, place) = around.picking.searched();
        let against = around
            .model
            .posed()
            .ok_or("The robot is being read.")
            .and_then(|posed| self.against(posed, around.head));
        let is_searching = self.worst.is_searching();
        for (among, name, moves) in Among::ALL {
            let own = compared(around, against == Ok(GhostOf::Setpoint), among);
            let off = stopped_by(against, is_searching, (&own, moves));
            let joints = if around.selected.is_empty() {
                ""
            } else {
                " of the selected joints"
            };
            let about = format!(
                "Puts the playhead to the moment of the largest error{joints} in {place}, of the joints that {}.",
                verb(among)
            );
            let is_clicked = ui.add(ActionButton::new(name, about).disabled_because(off)).clicked();
            let Some(against) = against.ok().filter(|_| is_clicked) else {
                continue;
            };
            // a selection cuts the search down to its joints, without one it takes them all
            let joints = if around.selected.is_empty() { Vec::new() } else { own };
            match MaxLen::new(around.model.name().to_owned()).ok().zip(MaxLen::new(joints).ok()) {
                Some((name, joints)) => self.worst.start(&self.api, (among, WorstSearchOwned { name, against, range, joints })),
                None => self.worst.said = Some("A name of this pose set is longer than a search takes.".to_owned()),
            }
        }
        let off = (!is_searching).then_some("No search for the largest error runs.");
        let stop = ActionButton::new("Stop", "Stops the search. The playhead stays where it is.").disabled_because(off);
        if ui.add(stop).clicked() {
            self.worst.stop();
        }
        if is_searching {
            ui.muted_label("searching");
        }
    }
}

/// The joints the second robot has no value of and, unless it `is_run`, another recording, those without a setpoint.
fn absent(ui: &mut Ui, (ghost, posed): (&Ghost, &Posed), is_run: bool) {
    let has_setpoint = |name: &str| posed.set.setpoints.iter().any(|setpoint| setpoint.joint.as_str() == name);
    let missing = ghost.moment.joints().iter().filter_map(|(name, state)| match state {
        JointStateAt::NoValue { why } if is_run || has_setpoint(name) => Some(format!("{name} ({})", words::why(*why))),
        _ => None,
    });
    let missing: Vec<String> = missing.collect();
    if !missing.is_empty() {
        let text = format!("No value to compare with: {}", missing.join(", "));
        let about = "Nobody knows where the second robot has these joints. What hangs on them is not drawn see-through.";
        Tip::new("No value to compare with").text(about).show(ui.muted_label(&text));
    }
    let without = posed
        .set
        .joints
        .iter()
        .map(|bound| bound.joint.as_str())
        .filter(|name| !is_run && !has_setpoint(name));
    let without: Vec<&str> = without.collect();
    if !without.is_empty() {
        let text = format!("No setpoint: {}", without.join(", "));
        let about = "These joints stand as they are measured. Open one in the list to choose its setpoint.";
        Tip::new("No setpoint").text(about).show(ui.muted_label(&text));
    }
}

/// Why no search starts now for the joints `own`, those that are compared of the ones a number `moves` in this way.
fn stopped_by(against: Result<GhostOf, &str>, is_searching: bool, (own, moves): (&[JointNameOwned], &str)) -> Option<String> {
    match against {
        Err(why) => Some(why.to_owned()),
        Ok(_) if is_searching => Some("A search runs: wait for it or stop it.".to_owned()),
        Ok(_) => own.is_empty().then(|| format!("None of the joints that are compared {moves}.")),
    }
}

const fn verb(among: Among) -> &'static str {
    match among {
        Among::Turning => "turn",
        Among::Sliding => "slide",
    }
}

/// The joints a search `among` compares: the bound ones, of the selected ones where some are, and only those with a setpoint where
/// it `needs_setpoint`.
fn compared(around: Around<'_>, needs_setpoint: bool, among: Among) -> Vec<JointNameOwned> {
    let wanted = match among {
        Among::Turning => Moves::Turns,
        Among::Sliding => Moves::Slides,
    };
    let is_compared = |(nth, row): &(usize, &Row)| {
        let is_chosen = around.selected.is_empty() || around.selected.contains(nth);
        is_chosen && row.moves == wanted && row.binding.is_some() && (!needs_setpoint || row.setpoint.is_some())
    };
    let rows = around.model.rows().iter().enumerate().filter(is_compared);
    rows.filter_map(|(_, row)| Some(JointNameOwned(row.binding.as_ref()?.joint.clone()))).collect()
}

/// The joints furthest off at the playhead.
fn worst(ui: &mut Ui, ghost: &Ghost) {
    let worst = ghost.worst();
    let told: Vec<String> = [worst.turning, worst.sliding]
        .into_iter()
        .flatten()
        .map(|error| format!("{} {} off", error.joint.as_str(), words::amount(error.off)))
        .collect();
    let text = if told.is_empty() {
        "Worst joint: none has both values here".to_owned()
    } else {
        format!("Worst joint: {}", told.join(", "))
    };
    let about = "The joint furthest off at the playhead: its measured value less the other one. An angle and a length do not compare, \
                 so there is one of each.";
    Tip::new("Worst joint").text(about).show(ui.label(text));
}
