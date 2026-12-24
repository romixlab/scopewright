//! The settings groups of the modules, each a list of fields made from the model the module gave: a module the app has
//! never seen gets the same rows as one that comes with it.

use crate::layers::{Below, Field as Place, Groups, get, set, unknown};
use serde_json::Value;
use sw_tree::form::{Hint, words};
use sw_tree::{Field, Group};
use ww_json::Codec;
use ww_self::{ApiBundleOwned, TypeOwned, ValueOwned};

/// A settings group of a module.
pub(crate) struct GroupForm {
    /// Its id, the key of its settings in every layer.
    pub(crate) id: String,
    /// Its name.
    pub(crate) label: String,
    /// Whether modules share it: its id is not of one module.
    pub(crate) shared: bool,
    /// Its fields; why there are none, where the model gives no form.
    pub(crate) fields: Result<Fields, String>,
}

/// The fields of a group, and the model their values are read with.
pub(crate) struct Fields {
    /// The model.
    pub(crate) model: ApiBundleOwned,
    /// The fields in the order of the module, those of a struct each on its own.
    pub(crate) rows: Vec<Row>,
}

/// A field of a group.
pub(crate) struct Row {
    /// Its name and those of the structs around it, the outer first.
    pub(crate) path: Vec<String>,
    /// Its name in words.
    pub(crate) name: String,
    /// Its doc comment.
    pub(crate) about: String,
    /// The type of its value.
    pub(crate) ty: TypeOwned,
    /// The unit and the range of its type, or of the type inside an `Option`.
    pub(crate) hint: Hint,
    /// Whether it is an `Option` of a struct: a layer can set some of the struct's fields.
    partial: bool,
}

/// A layer of settings, the weakest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    /// The value the module comes with.
    Module,
    /// The program's settings.
    Program,
    /// The project's.
    Project,
    /// Those of this export.
    Export,
}

/// A value in force and the layer that gives it.
pub(crate) struct InForce {
    /// The value.
    pub(crate) value: ValueOwned,
    /// The strongest layer that sets it.
    pub(crate) from: Layer,
}

impl GroupForm {
    /// The group `id` with the model `given`, or why the model did not come.
    pub(crate) fn new((id, label): (String, String), shared: bool, given: Result<&[u8], String>) -> Self {
        let fields = given.and_then(|bytes| Group::described(bytes).map_err(|error| error.to_string()));
        let fields = fields.map(|(group, model)| {
            let mut rows = Vec::new();
            add_rows(&group, (&[], ""), &model, &mut rows);
            Fields { model, rows }
        });
        Self { id, label, shared, fields }
    }

    /// The names of its fields; none where the model gives no form.
    pub(crate) fn paths(&self) -> Vec<&[String]> {
        let rows = self.fields.as_ref().map_or(&[][..], |fields| fields.rows.as_slice());
        rows.iter().map(|row| row.path.as_slice()).collect()
    }

    /// The fields `groups` hold for it that the module does not have.
    pub(crate) fn unknown(&self, groups: &Groups) -> Vec<Vec<String>> {
        if self.fields.is_err() {
            return Vec::new();
        }
        unknown(groups, &self.id, &self.paths())
    }

    /// Takes the fields the module does not have out of `groups`.
    pub(crate) fn drop_unknown(&self, groups: &mut Groups) {
        for path in self.unknown(groups) {
            set(groups, (&self.id, &path), None);
        }
    }
}

/// Adds a row for each field of `group`, whose fields lie under `outer`, a path and its name in words.
fn add_rows(group: &Group, (outer, outer_name): (&[String], &str), model: &ApiBundleOwned, rows: &mut Vec<Row>) {
    for ((ident, field), (ty, about)) in group.fields.iter().zip(group.defs()) {
        let path: Vec<String> = outer.iter().chain([ident]).cloned().collect();
        let name = if outer_name.is_empty() {
            words(ident)
        } else {
            format!("{outer_name} / {}", words(ident))
        };
        if let Field::Group(inner) = field
            && inner.named
        {
            add_rows(inner, (&path, &name), model, rows);
            continue;
        }
        let inner = match field {
            Field::Maybe { some_ty, .. } => Field::new(some_ty, model).ok(),
            _ => None,
        };
        let hint = match inner.as_ref().unwrap_or(field) {
            Field::Text { hint, .. } => hint.clone(),
            _ => Hint::default(),
        };
        let partial = matches!(inner, Some(Field::Group(_)));
        rows.push(Row { path, name, about, ty: ty.clone(), hint, partial });
    }
}

impl Fields {
    /// The value of `row` of the group `id` under `layers`, the weakest first. A layer whose value does not read is
    /// skipped, as an export skips it. `None` where no layer gives a value.
    pub(crate) fn in_force(&self, id: &str, row: &Row, layers: &[(Layer, &Groups)]) -> Option<InForce> {
        let codec = Codec::new(&self.model).strict_units();
        let place: Place<'_> = (id, &row.path);
        let mut found: Option<(Value, InForce)> = None;
        for (from, groups) in layers {
            let Some(given) = get(groups, place) else { continue };
            let json = match (&found, given) {
                (Some((Value::Object(below), _)), Value::Object(fields)) if row.partial => {
                    let mut all = below.clone();
                    all.extend(fields.iter().map(|(name, value)| (name.clone(), value.clone())));
                    Value::Object(all)
                }
                _ => given.clone(),
            };
            if let Ok(value) = codec.from_json(&json, &row.ty) {
                found = Some((json, InForce { value, from: *from }));
            }
        }
        found.map(|(_, in_force)| in_force)
    }

    /// `value` of `row` as a layer holds it.
    pub(crate) fn json(&self, row: &Row, value: &ValueOwned) -> Result<Value, String> {
        let codec = Codec::new(&self.model).strict_units();
        codec.to_json(value, &row.ty).map_err(|error| error.to_string())
    }
}

/// The settings of a project once it keeps those of an export: `own` goes over `below`'s field by field. The settings
/// of modules that are not here stay as they are; a field a module no longer has goes when its group changes.
pub(crate) fn kept(own: &Groups, below: &Below, forms: &[GroupForm]) -> Groups {
    let mut project = below.project.clone();
    for form in forms.iter().filter(|form| own.contains_key(&form.id)) {
        for path in form.paths() {
            if let Some(value) = get(own, (&form.id, path)) {
                set(&mut project, (&form.id, path), Some(value.clone()));
            }
        }
        form.drop_unknown(&mut project);
    }
    project
}
