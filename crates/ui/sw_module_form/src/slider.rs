//! The slider beside a number, for what follows it while it is dragged (DATA-17).

use crate::edit::{Drafts, take};
use crate::fields::Groups;
use crate::group::{Fields, GroupForm, Layer, Row};
use core::ops::RangeInclusive;
use egui::{Id, Slider, SliderClamping, Ui, WidgetInfo};
use sw_tree_form::Field;
use ve_theme::Tip;
use ww_self::{ApiBundleOwned, ValueOwned};

/// The widest range a slider covers whole. A wider one is too coarse, so the slider stays near the module's own value, or
/// near the one that was written where the module has none.
const WHOLE_RANGE_MAX: f64 = 1000.0;
/// How many times the module's own value the slider goes up, and down.
const NEAR: f64 = 100.0;
/// How long it is, in points: the row with its range and its reset fits beside a plot.
const LENGTH: f32 = 64.0;

/// Draws a slider for `row` where its value is a number with ends, near the module's own, or above 0; it writes into `own`.
/// An optional number has one while it is set.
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
    let kept = Id::unique(("sw_module_form.slider", &group.id, &row.path));
    let near = ui.data(|data| data.get_temp::<f64>(kept));
    let Some(slid) = Slid::of(inner(&mut field), modules.map(|mut field| inner(&mut field).clone()).as_ref(), near, model) else {
        return Ok(());
    };
    let Slid { mut value, unit, range, near, is_whole } = slid;
    // the range stays while the value is dragged through it
    if let Some(near) = near {
        ui.data_mut(|data| data.insert_temp(kept, near));
    }
    let is_near = *range.start() > 0.0 && *range.end() / *range.start() > NEAR;
    let slider = Slider::new(&mut value, range.clone())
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
    let number = if is_whole {
        value.round().to_string()
    } else {
        short(value, &range)
    };
    inner(&mut field).set_plain(&written(&number, &unit), model);
    let taken = field.value(model).map_err(|error| error.to_string())?;
    drafts.remove(&(group.id.clone(), row.path.clone()));
    take(own, (group, fields, row), &taken, under.as_ref())
}

/// The field inside an optional one that is set, else `field` itself.
fn inner(field: &mut Field) -> &mut Field {
    match field {
        Field::Maybe { inner: Some(inner), .. } => inner,
        other => other,
    }
}

/// The number the slider stays near where the module has none: the one `kept` while `value` is near it, else `value`.
fn anchor(kept: Option<f64>, value: f64) -> Option<f64> {
    let is_near = |kept: &f64| (kept / NEAR..=kept * NEAR).contains(&value);
    kept.filter(is_near).or_else(|| (value > 0.0).then_some(value))
}

/// What the slider covers: from end to end, else near the `own` value of the module; `None` where neither can be.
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

/// A number as the slider has it.
struct Slid {
    value: f64,
    /// What follows it in the text of the field; empty for none.
    unit: String,
    range: RangeInclusive<f64>,
    /// The number the range is around where the module has none.
    near: Option<f64>,
    /// Whether its type takes whole numbers alone.
    is_whole: bool,
}

impl Slid {
    /// The number of `field`, near that of `modules` or from end to end, else near the one `kept` from the last frame; `None`
    /// where it has no slider.
    fn of(field: &Field, modules: Option<&Field>, kept: Option<f64>, model: &ApiBundleOwned) -> Option<Self> {
        let Field::Text { hint, .. } = field else { return None };
        // a text may read as a number
        if matches!(field.value(model), Ok(ValueOwned::String(_))) {
            return None;
        }
        let plain = field.plain(model)?;
        let (value, unit) = number(&plain)?;
        // the module's value counts where it is in the same unit
        let own = modules.and_then(|field| field.plain(model));
        let own = own.as_deref().and_then(number).filter(|(_, other)| *other == unit).map(|(own, _)| own);
        let ends = [&hint.least, &hint.most].map(|end| end.parse::<f64>().ok());
        // the ends are in the unit of the type, as a number without one is
        let is_of_type = unit.is_empty() || unit == hint.unit;
        if !is_of_type && ends.iter().any(Option::is_some) {
            return None;
        }
        let near = own.filter(|own| *own > 0.0).is_none().then(|| anchor(kept, value)).flatten();
        let range = range(ends, own.filter(|own| *own > 0.0).or(near))?;
        let is_taken = |number: f64| {
            let mut other = field.clone();
            other.set_plain(&written(&number.to_string(), unit), model);
            other.value(model).is_ok()
        };
        let is_whole = is_whole(&range, [Some(value), own], is_taken);
        Some(Self { value, unit: unit.to_owned(), range, near, is_whole })
    }
}

/// `number` with `unit` as a field takes it.
fn written(number: &str, unit: &str) -> String {
    if unit.is_empty() {
        number.to_owned()
    } else {
        format!("{number} {unit}")
    }
}

/// The number of `plain` and its unit, as in `5 row`; empty for none.
fn number(plain: &str) -> Option<(f64, &str)> {
    let (number, unit) = plain.split_once(' ').unwrap_or((plain, ""));
    let number = number.parse::<f64>().ok().filter(|number| number.is_finite())?;
    Some((number, unit))
}

/// Whether a type takes whole numbers alone, as `is_taken` says of a number. Each one asked for lies in `range` or is a
/// value of the type, or a type with near ends would refuse it for them.
fn is_whole(range: &RangeInclusive<f64>, values: [Option<f64>; 2], is_taken: impl Fn(f64) -> bool) -> bool {
    let (start, end) = (*range.start(), *range.end());
    let between = [start, end, start.floor() + 0.5].into_iter().chain(values.into_iter().flatten());
    !between.filter(|number| number.fract() != 0.0).any(is_taken)
}

/// `value` with three digits, as a slider is no finer: `0.0123`. The ends of `range` stay as they are.
fn short(value: f64, range: &RangeInclusive<f64>) -> String {
    // the nearest number with these digits, written without an exponent
    let short = format!("{value:.2e}").parse::<f64>().unwrap_or(value);
    short.clamp(*range.start(), *range.end()).to_string()
}

#[cfg(test)]
mod tests {
    use super::{Slid, anchor, is_whole, number, range, short};
    use crate::group::GroupForm;
    use sw_tree_form::Field;
    use ww_self::{TypeOwned, ValueOwned};

    #[test]
    fn a_text_that_reads_as_a_number_has_no_slider() {
        let shape = sw_steps::built_in().shape().expect("the module describes itself");
        let group = shape.groups.first().expect("a group");
        let form = GroupForm::new((group.id.clone(), group.label.clone()), false, Ok(&group.model));
        let model = form.fields.expect("its model reads").model;
        let text = Field::of_value(&ValueOwned::String("5 V".to_owned()), &TypeOwned::String, &model).expect("a text");
        assert!(Slid::of(&text, Some(&text), None, &model).is_none());
    }

    #[test]
    fn a_slider_goes_from_end_to_end_or_stays_near_the_modules_value() {
        assert_eq!(range([Some(0.0), Some(12.0)], Some(3.0)), Some(0.0..=12.0));
        assert_eq!(range([None, None], Some(1e5)), Some(1e3..=1e7));
        assert_eq!(range([Some(1.0), Some(4e9)], Some(50.0)), Some(1.0..=5e3));
        assert_eq!(range([None, None], Some(0.0)), None, "near nothing there is no range");
        assert_eq!(range([None, None], None), None);
    }

    #[test]
    fn without_a_value_of_the_module_the_slider_stays_near_the_one_written() {
        assert_eq!(anchor(None, 50.0), Some(50.0));
        assert_eq!(anchor(Some(50.0), 4000.0), Some(50.0), "a value on the way does not move the range");
        assert_eq!(anchor(Some(50.0), 6000.0), Some(6000.0), "one written past its end does");
        assert_eq!(anchor(None, 0.0), None);
    }

    #[test]
    fn a_dragged_number_has_three_digits() {
        let short = |value| short(value, &(0.001..=20_000.0));
        assert_eq!([12345.678, 0.012_345, 5.0].map(short), ["12300", "0.0123", "5"]);
    }

    #[test]
    fn a_dragged_number_does_not_pass_the_ends() {
        let range = 1.234..=4.567;
        assert_eq!([1.234, 4.567].map(|end| short(end, &range)), ["1.234", "4.567"]);
    }

    #[test]
    fn a_number_is_read_beside_its_unit() {
        assert_eq!(number("7 row"), Some((7.0, "row")));
        assert_eq!(number("0.5"), Some((0.5, "")));
        assert_eq!(number("a;b"), None);
        assert_eq!(number("inf"), None);
    }

    #[test]
    fn a_type_with_near_ends_is_not_taken_for_whole_numbers() {
        let within = |least: f64, most: f64| move |number: f64| (least..=most).contains(&number);
        assert!(!is_whole(&(0.6..=1.4), [Some(1.0), None], within(0.6, 1.4)));
        assert!(!is_whole(&(0.0..=0.4), [Some(0.0), None], within(0.0, 0.4)));
        assert!(is_whole(&(1.0..=32.0), [Some(2.0), Some(2.0)], |number| number.fract() == 0.0));
    }
}
