//! A property's row: Read, Watch for one a host observes, an editor of a new value with Write, and the last answer. A constant or read-only
//! property keeps Write disabled with the reason, a write-only one Read.

use crate::draw::Draw;
use crate::editor::ValueEditor;
use crate::label;
use crate::outcome;
use crate::request::Ask;
use crate::state::{Last, Op, Place};
use crate::stream;
use egui::{Button, Id, Role, Ui};
use sw_tree::Path;
use sw_tree_form::Field;
use ve_theme::{Tip, UiExt as _};
use wire_weaver::by_path::write_error;
use ww_self::{ApiBundleOwned, ApiItemOwned, PropertyAccess, TypeOwned};

/// The property `item` at `path`, of type `ty`.
pub(crate) fn property(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, ty: &TypeOwned, access: PropertyAccess, id: Id) {
    let model = draw.model;
    let values = draw.settings.values;
    let blocked = draw.places.blocked(path);
    let (readable, unwritable) = match access {
        PropertyAccess::Const => (true, Some("The property is constant")),
        PropertyAccess::ReadOnly { .. } => (true, Some("The property is read-only")),
        PropertyAccess::ReadWrite { .. } => (true, None),
        PropertyAccess::WriteOnly => (false, None),
    };
    let named = label::named(draw, path);
    let unreadable = if readable { blocked } else { Some("The property is write-only") };
    read(draw, ui, item, path, unreadable);
    let observed = matches!(access, PropertyAccess::ReadOnly { observe: true } | PropertyAccess::ReadWrite { observe: true });
    // The elements of an array of properties are only read.
    if observed && !path.is_element() {
        stream::observe(draw, ui, item, path);
    }
    let place = draw.places.entry(path);
    if let Some(why) = unwritable {
        // No editor for a value that cannot be written; the button stays to say why.
        let write = ui.add_enabled(false, Button::new("Write"));
        let write = Tip::new("Write").off_because(Some(why)).show(write);
        label::name(&write, Role::Button, &format!("Write {named}"));
    } else {
        let about = format!("Write this value to {} on the device", item.ident);
        let action = Action {
            op: Op::Write,
            text: "Write",
            about: &about,
            why: blocked,
            named: &named,
        };
        if let Some(bytes) = value_form(ui, place, ty, model, id, &action) {
            draw.asks.push(Ask::Request { path: path.clone(), op: Op::Write, bytes });
        }
    }
    if let Some(last) = &place.last {
        outcome::last(ui, last, answered(last.op, ty, model, path), model, values);
    }
}

/// The type of what `op` on the property of type `ty` at `path` answers: the value, or the error a write is refused with.
fn answered<'m>(op: Op, ty: &'m TypeOwned, model: &'m ApiBundleOwned, path: &Path) -> Option<&'m TypeOwned> {
    match op {
        Op::Write => write_error(model, &path.wire()),
        _ => Some(ty),
    }
}

/// Read for the property `item` at `path`, disabled for the reason `why`.
fn read(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, why: Option<&'static str>) {
    let read = ui.add_enabled(why.is_none(), Button::new("Read"));
    let read = Tip::new("Read")
        .text(format!("Read {} from the device; its value shows after =", item.ident))
        .off_because(why)
        .show(read);
    label::name(&read, Role::Button, &format!("Read {}", label::named(draw, path)));
    if read.clicked() {
        draw.asks.push(Ask::Request { path: path.clone(), op: Op::Read, bytes: Vec::new() });
    }
}

/// The button of a value's form.
pub(crate) struct Action<'a> {
    /// What the value is for.
    pub(crate) op: Op,
    /// The button's text: "Write".
    pub(crate) text: &'a str,
    /// What a click does.
    pub(crate) about: &'a str,
    /// Why it is disabled, if it is.
    pub(crate) why: Option<&'a str>,
    /// The place by name: "bank[0].threshold".
    pub(crate) named: &'a str,
}

/// An editor of a value of `ty` kept in `place`, then the button of `action` that gives the value's bytes when
/// clicked. A value that does not encode becomes the place's last answer instead.
pub(crate) fn value_form(
    ui: &mut Ui,
    place: &mut Place,
    ty: &TypeOwned,
    model: &ApiBundleOwned,
    id: Id,
    action: &Action<'_>,
) -> Option<Vec<u8>> {
    let Action { op, text, about, why, named } = *action;
    let field = place.field.get_or_insert_with(|| Field::new(ty, model).map_err(|error| error.to_string()));
    let why = match field {
        Ok(field) => {
            ValueEditor::new(model, id.with("value"), &format!("Value of {named}")).show_with_reset(ui, field);
            why
        }
        Err(error) => {
            let crit = ui.tokens().colors.crit;
            Tip::new("No editor")
                .text(format!("No editor for its type: {error}"))
                .show(ui.colored_label(crit, "…"));
            Some("Its type has no editor")
        }
    };
    let button = ui.add_enabled(why.is_none(), Button::new(text));
    let button = Tip::new(text).text(about).off_because(why).show(button);
    label::name(&button, Role::Button, &format!("{text} {named}"));
    let clicked = button.clicked();
    let Ok(field) = field else { return None };
    if !clicked {
        return None;
    }
    let encoded = field.value(model).and_then(|value| match op {
        Op::Send => sw_tree::value::encode_item(&value, ty, model),
        Op::Call | Op::Read | Op::Write => sw_tree::value::encode(&value, ty, model),
    });
    match encoded {
        Ok(bytes) => {
            place.sent = field.value(model).and_then(|value| sw_tree::value::text_of(&value, ty, model)).unwrap_or_default();
            Some(bytes)
        }
        Err(error) => {
            place.last = Some(Last::refused(op, format!("The value is not valid: {error}")));
            None
        }
    }
}
