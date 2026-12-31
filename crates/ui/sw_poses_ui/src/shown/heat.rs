//! One quantity as the colour of the parts (FILE-37), and the same as text: beside a joint, on hover and in the legend, so that
//! nobody needs the colour.

use crate::legend::swatch;
use crate::rows::Row;
use crate::scene::Tints;
use crate::words;
use egui::{Color32, Rect, Sense, Ui, pos2, vec2};
use sw_commands::Posed;
use sw_poses::colours::share;
use sw_poses::moment::Moment;
use sw_poses_api::{ColourBindingOwned, ColourState};
use ve_chart::Palette;
use ve_theme::{Tip, Tokens, UiExt as _};
use ve_view3d::Part;

/// The strength in the palette of the low end. A weaker one is hardly told from the ground.
const FAINTEST: f64 = 60.0;
/// The strength of the high end.
const STRONGEST: f64 = 255.0;
/// How much of a part's colour is that of its value, from 0 to 1.
const TINT: f32 = 0.9;
/// The size of the scale in the legend, in points.
const BAR: egui::Vec2 = vec2(96.0, 10.0);
/// Steps of colour in that scale.
const STEPS: u8 = 32;

/// The quantity of one part at the playhead.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Heat {
    /// The part, by its place in the robot; `None` for one the robot does not have.
    pub(crate) part: Option<usize>,
    pub(crate) name: String,
    /// "temperature 48.25 °C", or that there is none and why.
    pub(crate) text: String,
    /// Its colour; `None` without a value.
    pub(crate) colour: Option<Color32>,
}

/// The colour of the share `share` of a scale, from 0 to 1.
fn ink(palette: &Palette, share: f64) -> Color32 {
    let strength = FAINTEST + (STRONGEST - FAINTEST) * share.clamp(0.0, 1.0);
    let [r, g, b] = palette.heat_at(strength.round() as u8);
    Color32::from_rgb(r, g, b)
}

/// A value beyond an end of the scale has the colour of that end, so words say it.
fn beyond(colour: &ColourBindingOwned, value: f64) -> &'static str {
    if value < colour.low {
        ", below the scale"
    } else if value > colour.high {
        ", above the scale"
    } else {
        ""
    }
}

/// The quantity of each part it is bound to.
pub(crate) fn told((posed, moment): (&Posed, &Moment), palette: &Palette) -> Vec<Heat> {
    let Some(colour) = &posed.set.colour else { return Vec::new() };
    let quantity = sw_panels::shown(colour.name.as_str());
    let told = moment.colours().iter().map(|part| {
        let (text, ink) = match part.state {
            ColourState::Held { value, taken } => {
                let age = words::stale(taken.age).map_or_else(String::new, |age| format!(", {age}"));
                let number = words::exact(value, colour.unit.as_str());
                (
                    format!("{quantity} {number}{}{age}", beyond(colour, value)),
                    Some(ink(palette, share(colour, value))),
                )
            }
            ColourState::NoValue { why } => (format!("no {quantity}: {}", words::why(why)), None),
            ColourState::Unknown(_) => (format!("no {quantity}: it is of a later version"), None),
        };
        Heat {
            part: posed.reading.robot.part(part.part.as_str()).map(|part| usize::from(part.get())),
            name: sw_panels::shown(part.part.as_str()),
            text,
            colour: ink,
        }
    });
    told.collect()
}

/// Colours the `parts` of the robot as `heats` say. One that is pointed at and one whose place nobody knows keep their own look.
pub(crate) fn tint(parts: &mut [Part], heats: &[Heat], tints: Tints) {
    for heat in heats {
        let Some(part) = heat.part.and_then(|part| parts.get_mut(part)) else {
            continue;
        };
        let is_lit = part.tint.is_some_and(|tint| tint.color == tints.lit);
        if !is_lit && part.opacity >= 1.0 {
            // without a value it is grey: its own colour could pass for one of the scale
            *part = part.clone().tinted(heat.colour.unwrap_or(tints.unknown), TINT);
        }
    }
}

impl Heat {
    /// The value with its colour, in a line of `ui`.
    pub(crate) fn label(&self, ui: &mut Ui) {
        let about = "The quantity that colours this part, at the playhead";
        match self.colour {
            Some(colour) => swatch(ui, (colour, &self.text), about),
            None => {
                Tip::new(self.name.as_str()).text(about).show(ui.muted_label(&self.text));
            }
        }
    }
}

/// The parts with a quantity that no row of the joints is of, a line each.
pub(crate) fn others(ui: &mut Ui, heats: &[Heat], rows: &[Row]) {
    let is_other = |heat: &&Heat| heat.part.is_none() || !rows.iter().any(|row| row.part == heat.part);
    for heat in heats.iter().filter(is_other) {
        ui.horizontal_wrapped(|ui| {
            Tip::new(heat.name.as_str())
                .text("A part of the robot that no joint of the list moves by itself")
                .show(ui.label(&heat.name));
            heat.label(ui);
        });
    }
}

/// The scale in words, for a picture: "temperature as colour: 20 °C to 80 °C".
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn scale_text(colour: &ColourBindingOwned) -> String {
    let [low, high] = [colour.low, colour.high].map(|end| words::exact(end, colour.unit.as_str()));
    format!("{} as colour: {low} to {high}", sw_panels::shown(colour.name.as_str()))
}

/// The scale with the numbers and the unit of both ends, and the parts without a value.
pub(crate) fn legend(ui: &mut Ui, colour: Option<&ColourBindingOwned>, heats: &[Heat]) {
    let Some(colour) = colour else { return };
    let palette = ve_chart_ui::palette(&Tokens::of_ui(ui));
    let name = sw_panels::shown(colour.name.as_str());
    let [low, high] = [colour.low, colour.high].map(|end| words::exact(end, colour.unit.as_str()));
    ui.horizontal_wrapped(|ui| {
        let about = format!("The colour of a part is its {name}. Hover the part, or look into the list of the joints, for the number.");
        Tip::new(name.as_str()).text(about).show(ui.label(&name));
        Tip::new("Low end")
            .value(low.as_str())
            .text("A part at this value or below has the faintest colour")
            .show(ui.label(&low));
        let (at, bar) = ui.allocate_exact_size(BAR, Sense::hover());
        for step in 0..STEPS {
            let edge = |step: u8| at.left() + at.width() * f32::from(step) / f32::from(STEPS);
            let piece = Rect::from_min_max(pos2(edge(step), at.top()), pos2(edge(step + 1), at.bottom()));
            ui.painter().rect_filled(piece, 0.0, ink(&palette, f64::from(step) / f64::from(STEPS - 1)));
        }
        let ends = format!("{low} to {high}");
        Tip::new("Scale").value(ends.as_str()).text("The colours between the two ends").show(bar);
        Tip::new("High end")
            .value(high.as_str())
            .text("A part at this value or above has the strongest colour")
            .show(ui.label(&high));
    });
    let missing: Vec<&str> = heats.iter().filter(|heat| heat.colour.is_none()).map(|heat| heat.name.as_str()).collect();
    if !missing.is_empty() {
        let text = format!("No {name}, drawn grey: {}", missing.join(", "));
        let about = "Nobody knows the value of these parts at the playhead. The list of the joints says why.";
        Tip::new(text.as_str()).text(about).show(ui.muted_label(&text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ends_of_the_scale_are_told_apart_from_each_other_and_from_the_ground() {
        for palette in [Palette::DARK, Palette::LIGHT] {
            let [r, g, b] = palette.ground;
            let (low, high) = (ink(&palette, 0.0), ink(&palette, 1.0));
            assert_ne!(low, high);
            assert_ne!(low, Color32::from_rgb(r, g, b));
            assert_eq!(ink(&palette, 7.0), high, "beyond the end is the end");
        }
    }

    #[test]
    fn a_part_that_is_pointed_at_or_nowhere_keeps_its_look() {
        let tints = Tints {
            unknown: Color32::GRAY,
            beyond: Color32::RED,
            lit: Color32::GREEN,
        };
        let heat = |part, colour| Heat {
            part: Some(part),
            name: String::new(),
            text: String::new(),
            colour,
        };
        let part = Part::mesh(0);
        let mut parts = [
            part.clone(),
            part.clone().tinted(tints.lit, 0.6),
            part.clone().see_through(0.4),
            part,
        ];
        let blue = Some(Color32::BLUE);
        tint(&mut parts, &[heat(0, blue), heat(1, blue), heat(2, blue), heat(3, None), heat(9, blue)], tints);
        let colours = parts.map(|part| part.tint.map(|tint| tint.color));
        assert_eq!(colours, [blue, Some(Color32::GREEN), None, Some(Color32::GRAY)]);
    }
}
