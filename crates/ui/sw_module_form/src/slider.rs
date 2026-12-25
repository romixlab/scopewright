//! The slider beside a number, for what follows it while it is dragged (DATA-17).

use crate::edit::{Drafts, take};
use crate::fields::Groups;
use crate::group::{Fields, GroupForm, Layer, Row};
use core::ops::RangeInclusive;
use egui::{Slider, SliderClamping, Ui, WidgetInfo};
use sw_tree::Field;
use ve_theme::Tip;

/// The widest range a slider covers whole. A wider one is too coarse, so the slider stays near the module's own value.
const WHOLE_RANGE_MAX: f64 = 1000.0;
/// How many times the module's own value the slider goes up, and down.
const NEAR: f64 = 100.0;
/// How long it is, in points: the row with its range and its reset fits beside a plot.
const LENGTH: f32 = 64.0;

/// Draws a slider for `row` where its value is a number with ends or near the module's own; it writes into `own`.
///
/// # Errors
///
/// Why what the slider says is not taken.
pub fn slide(
    ui: &mut Ui,
    (group, fields, row): (&GroupForm, &Fields, &Row),
    (own, drafts): (&mut Groups, &mut Drafts),
    module: &Groups,
) -> Result<(), String> {
    let model = &fields.model;
    let under = fields.in_force(&group.id, row, &[(Layer::Module, module)]);
    let Some(now) = fields.in_force(&group.id, row, &[(Layer::Module, module), (Layer::Export, own)]) else {
        return Ok(());
    };
    let Ok(mut field) = Field::of_value(&now.value, &row.ty, model) else {
        return Ok(());
    };
    let modules = under.as_ref().and_then(|under| Field::of_value(&under.value, &row.ty, model).ok());
    let number = |field: &Field| field.plain(model)?.parse::<f64>().ok().filter(|number| number.is_finite());
    let Field::Text { hint, .. } = &field else { return Ok(()) };
    let ends = [&hint.least, &hint.most].map(|end| end.parse::<f64>().ok());
    let Some((mut value, range)) = number(&field).zip(range(ends, modules.as_ref().and_then(number))) else {
        return Ok(());
    };
    // whether the type takes a number between two whole ones
    let mut half = field.clone();
    half.set_plain(&(range.start().floor() + 0.5).to_string(), model);
    let is_whole = half.value(model).is_err();
    let is_near = *range.start() > 0.0 && *range.end() / *range.start() > NEAR;
    let slider = Slider::new(&mut value, range)
        .show_value(false)
        .logarithmic(is_near)
        .step_by(if is_whole { 1.0 } else { 0.0 })
        // one that was written past the ends of the slider stays
        .clamping(SliderClamping::Never);
    let shown = ui.scope(|ui| {
        ui.spacing_mut().slider_width = LENGTH;
        ui.add(slider)
    });
    let shown = shown.inner;
    let name = format!("Slide {}", row.name);
    shown.widget_info(|| WidgetInfo::slider(true, value, name.as_str()));
    let has_changed = shown.changed();
    Tip::new(name.as_str()).text("The result follows while it is dragged").show(shown);
    if !has_changed {
        return Ok(());
    }
    field.set_plain(&if is_whole { value.round().to_string() } else { short(value) }, model);
    let taken = field.value(model).map_err(|error| error.to_string())?;
    drafts.remove(&(group.id.clone(), row.path.clone()));
    take(own, (group, fields, row), &taken, under.as_ref())
}

/// What the slider covers: from end to end, else near the module's `own` value; `None` where neither can be.
fn range(ends: [Option<f64>; 2], own: Option<f64>) -> Option<RangeInclusive<f64>> {
    if let [Some(least), Some(most)] = ends
        && least < most
        && most - least <= WHOLE_RANGE_MAX
    {
        return Some(least..=most);
    }
    let own = own.filter(|own| *own > 0.0)?;
    let least = ends[0].map_or(own / NEAR, |least| least.max(own / NEAR));
    let most = ends[1].map_or(own * NEAR, |most| most.min(own * NEAR));
    (least < most && most.is_finite()).then_some(least..=most)
}

/// `value` with three digits, as a slider is no finer: `0.0123`.
fn short(value: f64) -> String {
    // the nearest number with these digits, written without an exponent
    format!("{value:.2e}").parse::<f64>().unwrap_or(value).to_string()
}

#[cfg(test)]
mod tests {
    use super::{range, short};

    #[test]
    fn a_slider_goes_from_end_to_end_or_stays_near_the_modules_value() {
        assert_eq!(range([Some(0.0), Some(12.0)], Some(3.0)), Some(0.0..=12.0));
        assert_eq!(range([None, None], Some(1e5)), Some(1e3..=1e7));
        assert_eq!(range([Some(1.0), Some(4e9)], Some(50.0)), Some(1.0..=5e3));
        assert_eq!(range([None, None], Some(0.0)), None, "near nothing there is no range");
        assert_eq!(range([None, None], None), None);
    }

    #[test]
    fn a_dragged_number_has_three_digits() {
        assert_eq!([12345.678, 0.012_345, 5.0].map(short), ["12300", "0.0123", "5"]);
    }
}
