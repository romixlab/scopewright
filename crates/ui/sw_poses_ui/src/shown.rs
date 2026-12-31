//! What the view shows beside the pose (FILE-37): the arrows, one quantity as colour and the path of a point, each drawn, told in
//! words, and changed by a form or a drop.

mod aim;
mod arrow_form;
pub(crate) mod arrows;
mod colour_form;
mod draft;
pub(crate) mod heat;
pub(crate) mod path;
mod path_form;

use crate::model::{Ask, Beside, Model};
use crate::offers::{self, Offers};
use crate::rows::{Row, row_of_part};
use crate::scene::{Built, Tints};
use aim::{Aim, Taken, Way};
use arrow_form::ArrowForm;
use arrows::Inks;
use colour_form::ColourForm;
use core::hash::Hash;
use egui::{Id, Rect, RichText, Ui};
use heat::Heat;
use path::Paths;
use path_form::PathForm;
use sw_api_types::SessionTime;
use sw_commands::Commands;
use sw_fields_ui as field;
use sw_poses::moment::Moment;
use sw_poses_api::PoseSetOwned;
use sw_robot::Robot;
use ve_theme::{Tip, Tokens, UiExt as _};
use ve_view3d::{Mark, Part};

/// All of it for one view.
#[derive(Default)]
pub(crate) struct Extras {
    paths: Paths,
    /// The quantity of the parts at the playhead.
    pub(crate) heats: Vec<Heat>,
    /// A number that was dropped on a part and tells no unit: the person says what it is.
    asks: Option<Aim>,
    arrows: ArrowForm,
    colours: ColourForm,
    path: PathForm,
    /// The forms are open.
    is_open: bool,
}

/// What a form is drawn from.
pub(crate) struct Near<'a> {
    pub(crate) commands: &'a Commands,
    pub(crate) set: &'a PoseSetOwned,
    pub(crate) robot: &'a Robot,
    pub(crate) moment: Option<&'a Moment>,
    pub(crate) rows: &'a [Row],
    pub(crate) offers: Option<&'a Offers>,
    pub(crate) heats: &'a [Heat],
}

/// What a form makes of a number, or why it does not take it.
type Takes<'a> = dyn Fn(&Taken) -> Result<Beside, &'static str> + 'a;

/// The change a field makes that is dropped `at` a place of a form.
pub(crate) fn dropped(
    ui: &Ui,
    (id, at): (impl Hash + core::fmt::Debug, Rect),
    near: &Near<'_>,
    (does, takes): (&str, &Takes<'_>),
) -> Option<Beside> {
    let over = field::dragged(ui.ctx())?;
    let ask = offers::of_field(near.commands, &over).and_then(|of| takes(&Taken::of_field(&over, of)));
    let is_taken = ask.as_ref().map(|_| ()).map_err(|why| *why);
    field::offer(ui, ui.scope_id().with(id), at, (does, is_taken))?;
    ask.ok()
}

/// A menu of the named parts of `robot`.
pub(crate) fn part_choice(ui: &mut Ui, id: &str, robot: &Robot, chosen: &mut Option<String>) {
    let shown = chosen.as_deref().map_or_else(|| "choose a part".to_owned(), sw_panels::shown);
    let list = egui::ComboBox::from_id_salt(id).selected_text(&shown).show_ui(ui, |ui| {
        for name in robot.parts().iter().filter_map(|part| part.name.as_ref()) {
            ui.selectable_value(chosen, Some(name.clone()), sw_panels::shown(name));
        }
    });
    Tip::new("Part")
        .value(shown.as_str())
        .text("A part of the robot, by its name in the robot file")
        .show(list.response);
}

impl Extras {
    /// Takes what was read, and works out the texts and the colours of the parts at `head`.
    pub(crate) fn follow(&mut self, (model, commands): (&Model, &Commands), head: Option<SessionTime>, tokens: &Tokens) {
        self.paths.follow((model, commands), head);
        let stood = model.stood().filter(|(posed, _)| posed.set.colour.is_some());
        self.heats = stood.map_or_else(Vec::new, |stood| heat::told(stood, &ve_chart_ui::palette(tokens)));
    }

    /// Whether the forms are open, which need the tracks to choose from.
    pub(crate) const fn is_open(&self) -> bool {
        self.is_open
    }

    /// Colours the `parts` of the robot by their quantity.
    pub(crate) fn tint(&self, parts: &mut [Part], tints: Tints) {
        heat::tint(parts, &self.heats, tints);
    }

    /// The arrows and the path, to be drawn after the parts of the robot, and what stands at them.
    pub(crate) fn drawn(&self, built: &Built, model: &Model, tokens: &Tokens) -> (Vec<Part>, Vec<Mark>) {
        let Some((posed, moment)) = model.stood() else {
            return (Vec::new(), Vec::new());
        };
        let (mut parts, mut marks) = arrows::drawn(built, moment, Inks::of(tokens));
        if let Some(of) = self.paths.path().zip(posed.set.trace.as_ref()) {
            let (pieces, name) = path::drawn((built, moment), of, path::ink(tokens));
            parts.extend(pieces);
            marks.extend(name);
        }
        (parts, marks)
    }

    /// What the part numbered `part` says under the pointer; `None` for one without a quantity.
    pub(crate) fn hover(&self, part: usize) -> Option<String> {
        let heat = self.heats.iter().find(|heat| heat.part == Some(part))?;
        Some(format!("{}: {}", heat.name, heat.text))
    }

    /// Offers the robot in `room` to the field that is dragged, which is over the part numbered `part`.
    pub(crate) fn aim(&mut self, ui: &Ui, (room, part): (Rect, Option<usize>), (model, commands): (&Model, &Commands)) -> Option<Ask> {
        let over = field::dragged(ui.ctx())?;
        let posed = model.posed()?;
        let robot = &posed.reading.robot;
        let name = part.and_then(|part| robot.parts().get(part)).map(|part| part.name.clone());
        let aim = match name {
            None => Err("drop it on a part of the robot."),
            Some(None) => Err("this part has no name in the robot file."),
            Some(Some(part)) => offers::of_field(commands, &over).map(|of| Aim { part, number: Taken::of_field(&over, of) }),
        };
        let row = part.and_then(|part| row_of_part(robot, model.rows(), part)).and_then(|row| model.rows().get(row));
        // a number without a unit is taken, and the person is asked then
        let way = aim.as_ref().ok().and_then(|aim| Way::of_unit(&aim.number.unit));
        let ask = way.zip(aim.as_ref().ok()).map(|(way, aim)| way.ask(aim, &posed.set, row));
        let takes = match (&aim, &ask) {
            (Err(why), _) | (_, Some(Err(why))) => Err(*why),
            _ => Ok(()),
        };
        let does = does((aim.as_ref().ok(), way), row);
        field::offer(ui, Id::unique(("robot.drop part", model.name())), room, (&does, takes))?;
        if ask.is_none() {
            self.asks = aim.ok();
        }
        ask?.ok()
    }

    /// The legend, the reasons where something is missing, and the question about a number that was dropped.
    pub(crate) fn legend(&mut self, ui: &mut Ui, model: &Model) -> Option<Ask> {
        let (posed, built) = model.posed().zip(model.built())?;
        arrows::legend(ui, (&posed.set, built), model.stood().map(|(_, moment)| moment));
        heat::legend(ui, posed.set.colour.as_ref(), &self.heats);
        path::legend(ui, posed.set.trace.as_ref(), (self.paths.path(), self.paths.failure()));
        let aim = self.asks.as_ref()?;
        let robot = &posed.reading.robot;
        let part = robot.part(aim.part.as_str()).map(|part| usize::from(part.get()));
        let row = part.and_then(|part| row_of_part(robot, model.rows(), part)).and_then(|row| model.rows().get(row));
        let (ask, is_over) = aim.question(ui, &posed.set, row);
        if is_over {
            self.asks = None;
        }
        ask
    }

    /// The parts with a quantity that are no joints of the list, and the forms under it.
    pub(crate) fn forms(&mut self, ui: &mut Ui, (model, commands): (&Model, &Commands)) -> Option<Ask> {
        heat::others(ui, &self.heats, model.rows());
        let posed = model.posed()?;
        let near = Near {
            commands,
            set: &posed.set,
            robot: &posed.reading.robot,
            moment: model.stood().map(|(_, moment)| moment),
            rows: model.rows(),
            offers: model.offers(),
            heats: &self.heats,
        };
        let (arrows, colours, path) = (&mut self.arrows, &mut self.colours, &mut self.path);
        let (head, asked) = ve_basics::fold_rest(ui, "robot.shown", "Arrows, colours and path", |ui| {
            ui.label(RichText::new("Arrows").strong());
            let arrow = arrows.ui(ui, &near);
            ui.label(RichText::new("Colours").strong());
            let colour = ui.push_id("robot.colours", |ui| colours.ui(ui, &near)).inner;
            ui.label(RichText::new("Path").strong());
            arrow.or(colour).or_else(|| path.ui(ui, &near))
        });
        self.is_open = asked.is_some();
        Tip::new("Arrows, colours and path")
            .text("Forces and torques as arrows, one quantity as the colour of the parts, and the way of a point")
            .show(head);
        asked.flatten().map(Ask::Beside)
    }
}

/// What a drop does, in words.
fn does((aim, way): (Option<&Aim>, Option<Way>), row: Option<&Row>) -> String {
    let Some(aim) = aim else { return String::new() };
    let part = sw_panels::shown(&aim.part);
    let joint = row.map_or_else(String::new, |row| sw_panels::shown(&row.name));
    match way {
        Some(Way::Joint) => format!("Moves {joint} by this number"),
        Some(Way::Force) => format!("Shows it as a force at {part}"),
        Some(Way::Torque) => format!("Shows it as a torque at {joint}"),
        Some(Way::Colour) => format!("Colours {part} by it"),
        None => format!("Takes it at {part}, and asks what it is"),
    }
}
