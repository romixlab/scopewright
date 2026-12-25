//! The settings groups of the modules, each a list of fields made from the model the module gave: a module the app has
//! never seen gets the same rows as one that comes with it.

use crate::layers::{Below, Field as Place, Groups, get, set, unknown};
use serde_json::{Map, Value};
use sw_tree::form::{Hint, words};
use sw_tree::{Field, Group};
use ww_json::Codec;
use ww_self::{ApiBundleOwned, FieldOwned, FieldsOwned, TypeOwned, ValueOwned};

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
    /// Its doc comment, then those of the structs around it, the inner first.
    pub(crate) about: String,
    /// The type of its value.
    pub(crate) ty: TypeOwned,
    /// The unit and the range of its type, or of the type inside an `Option`.
    pub(crate) hint: Hint,
}

/// The structs around a field.
#[derive(Default)]
struct Around {
    /// Their names, the outer first.
    path: Vec<String>,
    /// The names in words.
    name: String,
    /// Their doc comments, the inner first, each after the struct's name.
    about: String,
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
            add_rows(&group, &Around::default(), &model, &mut rows);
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

/// Adds a row for each field of `group`, whose fields lie in the structs `outer`.
fn add_rows(group: &Group, outer: &Around, model: &ApiBundleOwned, rows: &mut Vec<Row>) {
    for ((ident, field), (ty, about)) in group.fields.iter().zip(group.defs()) {
        let path: Vec<String> = outer.path.iter().chain([ident]).cloned().collect();
        let name = if outer.name.is_empty() {
            words(ident)
        } else {
            format!("{} / {}", outer.name, words(ident))
        };
        if let Field::Group(inner) = field
            && inner.named
        {
            let about = if about.is_empty() { about } else { format!("{name}: {about}") };
            add_rows(inner, &Around { path, name, about: joined([about, outer.about.clone()]) }, model, rows);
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
        let about = joined([about, outer.about.clone()]);
        rows.push(Row { path, name, about, ty: ty.clone(), hint });
    }
}

/// The paragraphs of `parts`, without the empty ones.
pub(crate) fn joined<const N: usize>(parts: [String; N]) -> String {
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// The named fields of a struct of type `ty`, or of one in an `Option`.
fn defs_of<'m>(ty: &'m TypeOwned, model: &'m ApiBundleOwned) -> Option<&'m [FieldOwned]> {
    match ty.get_in_line(model).ok()? {
        TypeOwned::Box(inner) | TypeOwned::Option { some_ty: inner } => defs_of(inner, model),
        TypeOwned::Struct(item) => match &item.fields {
            FieldsOwned::Named(fields) => Some(fields),
            _ => None,
        },
        _ => None,
    }
}

impl Fields {
    /// The value of `row` of the group `id` under `layers`, the weakest first, as an export reads them: of a struct each
    /// layer sets the fields it names, and a wrong one is skipped alone. `None` where no layer gives a value.
    pub(crate) fn in_force(&self, id: &str, row: &Row, layers: &[(Layer, &Groups)]) -> Option<InForce> {
        let codec = Codec::new(&self.model).strict_units();
        let place: Place<'_> = (id, &row.path);
        let mut found: Option<(Value, InForce)> = None;
        for (from, groups) in layers {
            let below = found.as_ref().map(|(json, _)| json);
            let Some(json) = get(groups, place).and_then(|given| self.over(below, given, &row.ty)) else {
                continue;
            };
            if let Ok(value) = codec.from_json(&json, &row.ty) {
                found = Some((json, InForce { value, from: *from }));
            }
        }
        found.map(|(_, in_force)| in_force)
    }

    /// `given`, a value of `ty` in a layer, over the one `below` it. `None` where nothing of it counts.
    fn over(&self, below: Option<&Value>, given: &Value, ty: &TypeOwned) -> Option<Value> {
        let defs = defs_of(ty, &self.model);
        if let (Some(defs), Some(Value::Object(below)), Value::Object(given)) = (defs, below, given) {
            return self.fields_over(below, given, defs);
        }
        let codec = Codec::new(&self.model).strict_units();
        if codec.from_json(given, ty).is_ok() {
            return Some(given.clone());
        }
        // without the fields that are wrong it may be a value
        let (defs, Value::Object(given)) = (defs?, given) else {
            return None;
        };
        let right = self.fields_over(&Map::new(), given, defs)?;
        codec.from_json(&right, ty).is_ok().then_some(right)
    }

    /// The object `below` with the fields of `given` that count, of a struct with the fields `defs`. `None` where none does.
    fn fields_over(&self, below: &Groups, given: &Groups, defs: &[FieldOwned]) -> Option<Value> {
        let mut all = below.clone();
        let mut counts = false;
        for (name, value) in given {
            let def = defs.iter().find(|def| !def.is_flag() && def.ident.as_deref() == Some(name.as_str()));
            if let Some(value) = def.and_then(|def| self.over(below.get(name), value, &def.ty)) {
                all.insert(name.clone(), value);
                counts = true;
            }
        }
        counts.then_some(Value::Object(all))
    }

    /// `value` of `row` as a layer holds it, or why no layer can: a text over its limit has no value to read back.
    pub(crate) fn json(&self, row: &Row, value: &ValueOwned) -> Result<Value, String> {
        let codec = Codec::new(&self.model).strict_units();
        let json = codec.to_json(value, &row.ty).map_err(|error| error.to_string())?;
        codec.from_json(&json, &row.ty).map_err(|error| error.to_string())?;
        Ok(json)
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
