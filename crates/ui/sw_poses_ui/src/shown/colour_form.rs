//! The form of the quantity that colours the parts (FILE-37): its name, its unit, both ends, and the number of each part.

use crate::binding::{is_held, list};
use crate::model::Beside;
use crate::rows::source_text;
use crate::shown::aim::{Taken, with_part};
use crate::shown::draft::Draft;
use crate::shown::{Near, dropped, part_choice};
use egui::{DragValue, Ui};
use sw_poses_api::ColourBindingOwned;
use ve_theme::props::TextField;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// The farthest an end is typed.
const END_MOST: f64 = 1e12;
/// How wide the name and the unit are typed, in points.
const WIDTH: f32 = 130.0;

/// The form as it was drawn last.
#[derive(Default)]
pub(crate) struct ColourForm {
    /// The part chosen for another number.
    part: Option<String>,
    search: String,
    ends: Draft<(f64, f64)>,
}

impl ColourForm {
    pub(crate) fn ui(&mut self, ui: &mut Ui, near: &Near<'_>) -> Option<Beside> {
        let asked = near.set.colour.as_ref().and_then(|colour| self.bound(ui, colour, near));
        let (head, new) = ve_basics::fold_rest(ui, "robot.new colour", "Colour a part", |ui| self.new_one(ui, near));
        Tip::new("Colour a part")
            .text("Colours a part by a number, such as the temperature of its motor. A number dragged on the part does it too.")
            .show(head);
        asked.or(new.flatten())
    }

    /// The part to colour and the number it is coloured by.
    fn new_one(&mut self, ui: &mut Ui, near: &Near<'_>) -> Option<Beside> {
        part_choice(ui, "robot.colour part", near.robot, &mut self.part);
        let part = self.part.as_ref()?;
        let offer = list(ui, &mut self.search, near.offers)?;
        let number = Taken {
            name: offer.name,
            unit: offer.unit,
            of: (offer.source, offer.number),
        };
        with_part(near.set.colour.as_ref(), part, &number).ok().map(|colour| Beside::Colour(Some(colour)))
    }

    /// The quantity as it is bound; what the person changed of it.
    fn bound(&mut self, ui: &mut Ui, colour: &ColourBindingOwned, near: &Near<'_>) -> Option<Beside> {
        let mut now = colour.clone();
        words(ui, &mut now);
        if let Some((low, high)) = self.ends(ui, colour) {
            (now.low, now.high) = (low, high);
        }
        let mut dropped_there = None;
        let mut removed = None;
        for (nth, lane) in colour.parts.iter().enumerate() {
            let row = ui.horizontal_wrapped(|ui| {
                let part = sw_panels::shown(lane.part.as_str());
                let source = source_text(&lane.source, &lane.number);
                Tip::new(part.as_str())
                    .value(source.as_str())
                    .text("The part and the number that colours it")
                    .show(ui.label(format!("{part}: {source}")));
                if let Some(heat) = near.heats.iter().find(|heat| heat.name == part) {
                    heat.label(ui);
                }
                ui.push_id(nth, |ui| {
                    ui.add(ActionButton::new("No colour", "Takes the colour of this part away. Undo brings it back."))
                        .clicked()
                })
                .inner
            });
            if row.inner {
                removed = Some(nth);
            }
            let takes = |number: &Taken| with_part(Some(colour), lane.part.as_str(), number).map(|colour| Beside::Colour(Some(colour)));
            let at = row.response.rect.with_max_x(ui.max_rect().right());
            dropped_there = dropped_there.or(dropped(ui, (("robot.drop colour", nth), at), near, ("Colours this part", &takes)));
        }
        if let Some(nth) = removed {
            now.parts.remove(nth);
        }
        let about = "Takes the quantity away: the parts have the colours of the robot file again. Undo brings it back.";
        if ui.add(ActionButton::new("Remove colours", about)).clicked() {
            return Some(Beside::Colour(None));
        }
        dropped_there.or_else(|| (now != *colour).then_some(Beside::Colour(Some(now))))
    }

    /// Both ends of the scale; the new ones once they are let go of.
    fn ends(&mut self, ui: &mut Ui, colour: &ColourBindingOwned) -> Option<(f64, f64)> {
        let (low, high) = self.ends.follow(&(colour.low, colour.high));
        let speed = ((*high - *low).abs() * 0.01).clamp(1e-6, END_MOST);
        let mut is_settled = true;
        ui.horizontal(|ui| {
            for (name, about, end) in [
                ("Low end", "The value with the faintest colour", &mut *low),
                ("High end", "The value with the strongest colour", &mut *high),
            ] {
                let label = ui.label(name);
                let field = DragValue::new(end).speed(speed).range(-END_MOST..=END_MOST).max_decimals(6);
                let field = field.suffix(format!(" {}", colour.unit.as_str()));
                let field = Tip::new(name).text(about).show(ui.add(field)).labelled_by(label.id);
                is_settled &= !is_held(&field);
            }
        });
        if *low >= *high {
            ve_theme::props::notice(ui, Tone::Warn, "The high end has to be above the low end: it is taken then.");
            return None;
        }
        self.ends.settled(is_settled)
    }
}

/// The name of the quantity and its unit.
fn words(ui: &mut Ui, colour: &mut ColourBindingOwned) {
    ui.horizontal_wrapped(|ui| {
        let name = TextField::new(colour.name.as_str())
            .label("Quantity")
            .hint("temperature")
            .tooltip("What the colours show, in your own words")
            .width(WIDTH)
            .id_salt("robot.quantity")
            .trim()
            .show(ui)
            .committed;
        if let Some(name) = name.filter(|name| !name.is_empty()).and_then(|name| MaxLen::new(name).ok()) {
            colour.name = name;
        }
        let unit = TextField::new(colour.unit.as_str())
            .label("Unit of the quantity")
            .hint("no unit")
            .tooltip("The unit of both ends. A track that says no unit is taken in this one; one that says another has no colour")
            .width(WIDTH)
            .id_salt("robot.quantity unit")
            .trim()
            .show(ui)
            .committed;
        if let Some(unit) = unit.and_then(|unit| MaxLen::new(unit).ok()) {
            colour.unit = unit;
        }
    });
}
