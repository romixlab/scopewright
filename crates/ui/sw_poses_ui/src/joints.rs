//! The list of the joints: each with its value, its track, its age and its limits, and the form to bind it.

use crate::binding::{Draft, bound_to};
use crate::model::Ask;
use crate::offers::{self, Offers};
use crate::rows::{Moves, Row, State, beyond_text, source_text};
use crate::shown::heat::Heat;
use crate::{setpoint, words};
use egui::{Id, RichText, Sense, Ui};
use sw_api_types::TrackId;
use sw_commands::Commands;
use sw_fields_ui as field;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};

/// The list as it was drawn last.
#[derive(Default)]
pub(crate) struct Joints {
    /// The joint whose form is open.
    open: Option<String>,
    draft: Draft,
    /// The setpoint in the form.
    told: setpoint::Draft,
}

/// What the list is drawn from.
pub(crate) struct Shown<'a> {
    pub(crate) commands: &'a Commands,
    /// The name of the pose set, which tells its joints from those of another.
    pub(crate) set: &'a str,
    pub(crate) rows: &'a [Row],
    /// The row whose part or whose lane is pointed at.
    pub(crate) lit: Option<usize>,
    /// The rows whose joints are selected.
    pub(crate) selected: &'a [usize],
    pub(crate) offers: Option<&'a Offers>,
    /// The quantity that colours the parts, at the playhead.
    pub(crate) heats: &'a [Heat],
}

/// What came of a frame of the list.
#[derive(Default)]
pub(crate) struct Did {
    pub(crate) asked: Option<Ask>,
    /// The row under the pointer.
    pub(crate) pointed: Option<usize>,
    /// The row that is lit as an item elsewhere of the same joint is pointed at.
    pub(crate) linked: Option<usize>,
    /// The row whose joint the wizard is asked for.
    pub(crate) finds: Option<usize>,
}

/// What links the items of a joint: its row, and its part in each view of the same set.
pub(crate) fn link<'a>(set: &'a str, row: &'a Row) -> (&'static str, &'a str, &'a str) {
    ("robot.joint", set, &row.name)
}

impl Joints {
    /// Whether a form is open, which needs the tracks to choose from.
    pub(crate) const fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(crate) fn ui(&mut self, ui: &mut Ui, shown: &Shown<'_>) -> Did {
        let mut did = Did::default();
        if shown.rows.is_empty() {
            ui.muted_label("No joint of this robot moves.");
        }
        for (nth, row) in shown.rows.iter().enumerate() {
            let at = ui.scope(|ui| self.row(ui, (nth, row), shown)).response.rect;
            let at = at.with_max_x(ui.max_rect().right());
            let pointed = ui.interact(at, Id::unique(("robot.row", shown.set, nth)), Sense::hover());
            if pointed.contains_pointer() {
                did.pointed = Some(nth);
            }
            if ve_basics::hover_link(ui, link(shown.set, row), &pointed) {
                did.linked = Some(nth);
            }
            if shown.lit == Some(nth) {
                let tokens = Tokens::of_ui(ui);
                ui.painter().rect_filled(at, tokens.radius.s, tokens.colors.accent.gamma_multiply(0.12));
            }
            did.asked = did.asked.or_else(|| dropped(ui, at, (nth, row), shown));
            if self.open.as_ref() == Some(&row.name) {
                let form = ui.indent(("robot.form", nth), |ui| {
                    if finds(ui, row) {
                        did.finds = Some(nth);
                    }
                    let bound = self.draft.ui(ui, row, shown.offers);
                    bound.or(self.told.ui(ui, row, shown))
                });
                did.asked = did.asked.or(form.inner);
            }
            ui.separator();
        }
        did
    }

    /// The two lines of a joint.
    fn row(&mut self, ui: &mut Ui, (nth, row): (usize, &Row), shown: &Shown<'_>) {
        ui.set_width(ui.available_width());
        let is_open = self.open.as_ref() == Some(&row.name);
        ui.horizontal(|ui| {
            let name = ui.add(egui::Button::selectable(is_open, RichText::new(sw_panels::shown(&row.name)).strong()));
            let about = "A joint of the robot. A click opens what it is bound to; a number dragged here from the timeline binds it.";
            if Tip::new(row.name.as_str()).text(about).show(name).clicked() {
                self.open = (!is_open).then(|| row.name.clone());
            }
            if shown.selected.contains(&nth) {
                let word = ui.label(RichText::new("selected").color(Tokens::of_ui(ui).colors.accent));
                let about = "A lane that moves this joint is selected in the project. A click on the part in the view lets go of it.";
                Tip::new("Selected").text(about).show(word);
            }
            state(ui, row);
        });
        ui.horizontal_wrapped(|ui| {
            source(ui, row, shown);
            if let State::Held { taken: Some(taken), .. } = &row.state {
                let age = format!("{} old", words::span(taken.age));
                Tip::new("Age")
                    .value(age.as_str())
                    .text("How long before the playhead the value was measured")
                    .show(ui.muted_label(&age));
            }
            if let Some(limits) = &row.limits {
                Tip::new("Limits")
                    .value(limits.as_str())
                    .text("What the robot file lets this joint reach")
                    .show(ui.muted_label(limits));
            }
            if let Some(heat) = row.part.and_then(|part| shown.heats.iter().find(|heat| heat.part == Some(part))) {
                heat.label(ui);
            }
        });
    }
}

/// The button that opens the wizard on the joint of `row`; whether it was clicked.
fn finds(ui: &mut Ui, row: &Row) -> bool {
    let why = match (&row.moves, &row.follows) {
        (Moves::No(why), _) => Some((*why).to_owned()),
        (_, Some(leader)) => Some(format!("It follows {leader}: find what moves that one.")),
        _ => None,
    };
    let about = "Finds the track, the sign, the ratio and the zero from a move you make by hand. It never moves a motor.";
    ui.add(ActionButton::new("Find it by a move", about).disabled_because(why)).clicked()
}

/// The value of the joint, or why it has none.
fn state(ui: &mut Ui, row: &Row) {
    let tokens = Tokens::of_ui(ui);
    match &row.state {
        State::Held { value, beyond, .. } => {
            let value = words::amount(*value);
            Tip::new("Value")
                .value(value.as_str())
                .text("At the playhead: the last one measured")
                .show(ui.label(&value));
            if let Some(beyond) = beyond {
                let text = beyond_text(*beyond);
                let label = ui.label(RichText::new(&text).color(Tone::Crit.ink(&tokens)));
                Tip::new("Beyond its limits")
                    .value(text.as_str())
                    .text("The robot is drawn with the value as it is")
                    .show(label);
            }
        }
        State::Missing(why) => {
            let label = ui.add(egui::Label::new(RichText::new("no value").color(Tone::Off.ink(&tokens))));
            Tip::new("No value")
                .text(format!("{why}. What hangs on this joint is drawn grey, as the robot file has it."))
                .show(label);
            ui.add(egui::Label::new(RichText::new(why).color(tokens.colors.text_muted)).truncate());
        }
    }
}

/// What moves the joint.
fn source(ui: &mut Ui, row: &Row, shown: &Shown<'_>) {
    if let Some(binding) = &row.binding {
        let name = source_text(&binding.source, &binding.number);
        let about = if row.track.is_some() {
            "The number that moves this joint"
        } else {
            "The project has no track of this name"
        };
        let label = ui.muted_label(&name).interact(Sense::click_and_drag());
        let label = Tip::new("Track").value(name.as_str()).text(about).show(label);
        if let Some(track) = row.track {
            field::pick_up(&label, || dragged(shown.commands, track, &binding.number));
        }
    } else if let Some(leader) = &row.follows {
        let text = format!("follows {leader}");
        Tip::new("Follows")
            .value(leader.as_str())
            .text("The robot file moves it with this joint")
            .show(ui.muted_label(&text));
    }
}

/// The number a joint is bound to as a field to drag elsewhere.
fn dragged(commands: &Commands, track: TrackId, number: &sw_poses_api::NumberPickOwned) -> Option<field::DraggedField> {
    let tracks = commands.captures().lanes().ok()?;
    let facts = tracks.get(sw_capture::eventfull_store::LaneTrack::of(track))?;
    let fields = field::of_recorded(commands, track, &facts.display);
    fields
        .into_iter()
        .find(|field| offers::of_field(commands, field).is_ok_and(|(_, own)| own == *number))
}

/// The binding a field makes that is dropped `at` the row.
fn dropped(ui: &Ui, at: egui::Rect, (nth, row): (usize, &Row), shown: &Shown<'_>) -> Option<Ask> {
    let over = field::dragged(ui.ctx())?;
    let to = match row.moves {
        Moves::No(why) => Err(why),
        Moves::Turns | Moves::Slides => offers::of_field(shown.commands, &over),
    };
    let tells_unit = matches!(&over.kind, field::FieldKind::Number(unit) if !unit.is_empty());
    let binding = to.and_then(|to| bound_to(row, to)).map(|bound| {
        // the unit that the track tells holds, as in the list
        let unit = if tells_unit { None } else { bound.unit };
        sw_poses_api::JointBindingOwned { unit, ..bound }
    });
    let does = format!("Moves {} by this number", row.name);
    let takes = binding.as_ref().map(|_| ()).map_err(|why| *why);
    field::offer(ui, Id::unique(("robot.drop", shown.set, nth)), at, (&does, takes))?;
    binding.ok().map(Ask::Bind)
}
