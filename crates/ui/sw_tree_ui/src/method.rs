//! A method's row: its signature with an editor for each argument, `(mode: Mode = Off, limit: Option<u16> = None)
//! -> Result<Mode, FakeError>`, the Call button and the last answer.

use crate::draw::Draw;
use crate::editor::ValueEditor;
use crate::label::{self, type_label};
use crate::outcome;
use crate::request::Ask;
use crate::state::{Last, Op};
use egui::{Button, Id, Label, Role, Ui};
use sw_tree::Path;
use sw_tree_form::Form;
use ve_theme::{Tip, UiExt as _};
use ww_self::{ApiBundleOwned, ApiItemOwned, ArgumentOwned, TypeOwned};

/// The arguments of `args` of the call `named`, each with its editor named `"limit of set_mode"`, and the return
/// type.
pub(crate) fn signature(
    ui: &mut Ui,
    form: &mut Result<Form, String>,
    (args, return_ty): (&[ArgumentOwned], Option<&TypeOwned>),
    model: &ApiBundleOwned,
    id: Id,
    named: &str,
) {
    // The signature's parts sit close; it stays in the row's own Ui so it wraps with the row.
    let spacing = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.label("(");
    match form {
        Ok(form) => {
            let count = form.fields.len();
            for (at, ((name, field), arg)) in form.fields.iter_mut().zip(args).enumerate() {
                ui.label(name.as_str());
                ui.add(Label::new(": ").selectable(false));
                type_label(ui, &arg.ty, model);
                ui.label(" = ");
                ValueEditor::new(model, id.with(at), &format!("{name} of {named}")).show_with_reset(ui, field);
                if at.saturating_add(1) < count {
                    ui.add(Label::new(", ").selectable(false));
                } else if ui.available_size_before_wrap().x > spacing {
                    // parts the button from the bracket; at the row's end the bracket is on the next row
                    ui.add_space(spacing);
                }
            }
        }
        Err(why) => {
            let crit = ui.tokens().colors.crit;
            Tip::new("No editor")
                .text(format!("The arguments cannot be filled in: {why}"))
                .show(ui.colored_label(crit, "…"));
        }
    }
    ui.label(") -> ");
    // The gap after the return type parts it from what follows.
    ui.spacing_mut().item_spacing.x = spacing;
    match return_ty {
        Some(ty) => type_label(ui, ty, model),
        None => {
            Tip::new("No value").text("It answers nothing but that it was done").show(ui.label("()"));
        }
    }
}

/// The method `item` at `path`, of `args` answering `return_ty`.
pub(crate) fn method(
    draw: &mut Draw<'_>,
    ui: &mut Ui,
    item: &ApiItemOwned,
    path: &Path,
    args: &[ArgumentOwned],
    return_ty: Option<&TypeOwned>,
    id: Id,
) {
    let model = draw.model;
    let values = draw.settings.values;
    let blocked = draw.places.blocked(path);
    let named = label::named(draw, path);
    let place = draw.places.entry(path);
    let form = place.form.get_or_insert_with(|| Form::of_args(args, model).map_err(|error| error.to_string()));
    signature(ui, form, (args, return_ty), model, id, &named);
    let why = blocked.or_else(|| form.is_err().then_some("The arguments cannot be filled in"));
    let call = ui.add_enabled(why.is_none(), Button::new("Call"));
    let call = Tip::new("Call")
        .text(format!("Call {} on the device with these arguments; its answer shows after =", item.ident))
        .off_because(why)
        .show(call);
    label::name(&call, Role::Button, &format!("Call {named}"));
    if call.clicked()
        && let Ok(form) = form
    {
        match form.encode(args, model) {
            Ok(bytes) => {
                place.sent = form.text(args, model).unwrap_or_default();
                draw.asks.push(Ask::Request { path: path.clone(), op: Op::Call, bytes });
            }
            Err(error) => place.last = Some(Last::refused(Op::Call, format!("The arguments are not valid: {error}"))),
        }
    }
    if let Some(last) = &place.last {
        outcome::last(ui, last, return_ty, model, values);
    }
}
