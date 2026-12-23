//! The editor of one value: a check box for a bool, a choice of variants with their fields for an enum, the fields of
//! a struct, a Some/None switch for an `Option`, and a Rust expression for any other type, red while it is no value
//! of it.

use crate::label::name;
use egui::{ComboBox, Id, TextEdit, Ui, WidgetType};
use sw_tree::{Choice, Field, Group, value};
use ve_theme::{Tip, UiExt as _};
use ww_self::ApiBundleOwned;

/// Width of a value's text, in points.
const TEXT_WIDTH: f32 = 96.0;

/// Draws the editor of `field`, named `named` for screen readers and tests, its widgets salted with `id`.
pub(crate) fn field(ui: &mut Ui, field: &mut Field, model: &ApiBundleOwned, id: Id, named: &str) {
    match field {
        Field::Bool(on) => {
            let check = Tip::new(named).text("true when checked").show(ui.checkbox(on, ""));
            name(&check, WidgetType::Checkbox, named);
        }
        Field::Choice(choice) => self::choice(ui, choice, model, id, named),
        Field::Group(group) => self::group(ui, group, model, id, named),
        Field::Maybe { .. } => maybe(ui, field, model, id, named),
        Field::Text { ty, text } => {
            let parsed = value::parse(text, ty, model);
            let edit = ui.scope(|ui| {
                if parsed.is_err() {
                    ui.style_mut().visuals.override_text_color = Some(ui.tokens().colors.crit);
                }
                ui.add(TextEdit::singleline(text).id(id).desired_width(TEXT_WIDTH))
            });
            name(&edit.inner, WidgetType::TextEdit, named);
            let ty = ty.human_name(false, model).unwrap_or_default();
            let about = match parsed {
                Ok(_) => {
                    format!("A value of {ty}, written as a Rust expression; a quantity as q!(120 Ω) or a number in its unit")
                }
                Err(error) => format!("Not a value of {ty}: {error}"),
            };
            Tip::new(named).text(about).show(edit.inner);
        }
    }
}

/// An enum: its variant from a list, then the fields of that variant.
fn choice(ui: &mut Ui, choice: &mut Choice, model: &ApiBundleOwned, id: Id, named: &str) {
    let mut chosen = choice.variant.clone();
    let combo = ComboBox::from_id_salt(id)
        .selected_text(chosen.as_str())
        .show_ui(ui, |ui| {
            for variant in choice.variants() {
                ui.selectable_value(&mut chosen, variant.to_owned(), variant);
            }
        })
        .response;
    let combo = Tip::new(named).text(format!("A variant of {}", choice.item.ident)).show(combo);
    name(&combo, WidgetType::ComboBox, named);
    if chosen != choice.variant
        && let Err(error) = choice.choose(&chosen, model)
    {
        let crit = ui.tokens().colors.crit;
        ui.colored_label(crit, error.to_string());
    }
    for (at, (field_name, inner)) in choice.fields.iter_mut().enumerate() {
        let field_name = if choice.named { field_name.clone() } else { at.to_string() };
        ui.label(format!("{field_name}:"));
        field(ui, inner, model, id.with(at), &format!("{named}.{field_name}"));
    }
}

/// A struct: its name, then each field's editor in braces.
fn group(ui: &mut Ui, group: &mut Group, model: &ApiBundleOwned, id: Id, named: &str) {
    let ident = group.item.ident.split('<').next().unwrap_or_default();
    Tip::new(named)
        .text(format!("A struct {}: fill in each field", group.item.ident))
        .show(ui.label(format!("{ident} {{")));
    for (at, (field_name, inner)) in group.fields.iter_mut().enumerate() {
        ui.label(format!("{field_name}:"));
        field(ui, inner, model, id.with(at), &format!("{named}.{field_name}"));
    }
    ui.label("}");
}

/// An `Option`: a button that switches it between `Some` and `None`, then the value inside.
fn maybe(ui: &mut Ui, maybe: &mut Field, model: &ApiBundleOwned, id: Id, named: &str) {
    let some = matches!(maybe, Field::Maybe { inner: Some(_), .. });
    let (text, about) = if some {
        ("Some", "Click to switch to None")
    } else {
        ("None", "Click to switch to Some")
    };
    let switch = Tip::new(named).value(text).text(about).show(ui.button(text));
    name(&switch, WidgetType::Button, &format!("{named}: Some or None"));
    if switch.clicked()
        && let Err(error) = maybe.set_some(!some, model)
    {
        let crit = ui.tokens().colors.crit;
        ui.colored_label(crit, error.to_string());
    }
    if let Field::Maybe { inner: Some(inner), .. } = maybe {
        field(ui, inner, model, id.with("some"), named);
    }
}
