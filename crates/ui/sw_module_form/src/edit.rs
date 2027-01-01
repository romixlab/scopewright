//! The editor of one field, and what a person wrote into it.

use crate::fields::{Groups, get, set};
use crate::group::{Fields, GroupForm, InForce, Layer, Row, joined};
use egui::{Id, Response, RichText, Ui};
use std::collections::BTreeMap;
use sw_tree_form::Field;
use sw_tree_ui::ValueEditor;
use ve_theme::{Tip, UiExt as _};
use ww_self::ValueOwned;

/// What a person writes into the fields: it stays as written while it is no value, or reads as another text.
pub type Drafts = BTreeMap<(String, Vec<String>), Draft>;

/// A field as a person left it.
pub struct Draft {
    field: Field,
    /// The value in force then. Once another one is, the draft is over.
    value: ValueOwned,
}

/// What became of a field in this frame.
pub struct Edited {
    /// The layer that gives its value.
    pub from: Layer,
    /// Whether what is written is taken, or why not; without a reason where it is no value at all.
    pub taken: Result<(), String>,
}

/// Draws the editor of `row`. What is written goes into `own`, over the layers `below`, the weakest first; a value they
/// give already is not kept there. `drafts` keeps what is written between frames.
///
/// `None` where no layer gives a value; an error where the value has no editor.
pub fn edit(
    ui: &mut Ui,
    id: Id,
    (group, fields, row): (&GroupForm, &Fields, &Row),
    (own, drafts): (&mut Groups, &mut Drafts),
    below: &[(Layer, &Groups)],
) -> Option<Result<Edited, String>> {
    let under = fields.in_force(&group.id, row, below);
    let in_force = |own: &Groups| {
        let layers: Vec<_> = below.iter().copied().chain([(Layer::Export, own)]).collect();
        fields.in_force(&group.id, row, &layers)
    };
    let mut now = in_force(own)?;
    let model = &fields.model;
    let key = (group.id.clone(), row.path.clone());
    let mut field = match drafts.remove(&key).filter(|draft| draft.value == now.value) {
        Some(draft) => draft.field,
        None => match Field::of_value(&now.value, &row.ty, model) {
            Ok(field) => field,
            Err(error) => return Some(Err(error.to_string())),
        },
    };
    let before = field.clone();
    ValueEditor::new(model, id, &row.name).about(&row.about).plain().show(ui, &mut field);
    let read = field.value(model);
    let taken = match &read {
        Ok(value) if field != before => {
            let taken = take(own, (group, fields, row), value, under.as_ref());
            // as it reads back, so that the text stays as written
            now = in_force(own).unwrap_or(now);
            taken
        }
        // one that was not taken says why until it changes
        Ok(value) if *value != now.value => fields.json(row, value).map(drop),
        Ok(_) => Ok(()),
        Err(_) => Err(String::new()),
    };
    drafts.insert(key, Draft { field, value: now.value });
    Some(Ok(Edited { from: now.from, taken }))
}

/// Sets `row` to `value` in `own`, or to nothing where the layers below give that value.
pub(crate) fn take(
    own: &mut Groups,
    (group, fields, row): (&GroupForm, &Fields, &Row),
    value: &ValueOwned,
    under: Option<&InForce>,
) -> Result<(), String> {
    let json = if under.is_some_and(|under| under.value == *value) {
        None
    } else {
        Some(fields.json(row, value)?)
    };
    set(own, (&group.id, &row.path), json);
    Ok(())
}

/// Whether `own` sets `row` of `group`.
pub fn is_own(own: &Groups, group: &GroupForm, row: &Row) -> bool {
    get(own, (&group.id, &row.path)).is_some()
}

/// Draws the name of `row`, with `about` on hover.
pub fn named(ui: &mut Ui, row: &Row, about: &str) -> Response {
    let tokens = ui.tokens();
    let name = RichText::new(row.name.as_str()).font(tokens.type_scale.caption.font_id());
    let name = ui.label(name.color(tokens.colors.text_muted));
    Tip::new(row.name.as_str()).text(about).show(name)
}

/// What the tooltip of `row` says: what it is for, its unit, its range and the value of the module.
pub fn about(fields: &Fields, row: &Row, module: Option<&InForce>) -> String {
    let default = module.and_then(|module| Field::of_value(&module.value, &row.ty, &fields.model).ok());
    let default = default.map(|field| field.brief(&fields.model)).unwrap_or_default();
    let facts = [("Unit", &row.hint.unit), ("Range", &row.hint.range), ("Default", &default)];
    let facts = facts.into_iter().filter(|(_, value)| !value.is_empty());
    let facts: Vec<String> = facts.map(|(what, value)| format!("{what}: {value}")).collect();
    joined([row.about.clone(), facts.join("\n")])
}
