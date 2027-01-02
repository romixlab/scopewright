//! The definitions the schemas of one answer share: each type once, under a name of its own.

use crate::FaceError;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// Where a schema refers to a definition.
const REFERENCE: &str = "$ref";
/// What a reference starts with, before the definition's name.
const PREFIX: &str = "#/$defs/";

/// The name of the definition `schema` refers to, if it is a reference.
pub(crate) fn referred(schema: &Value) -> Option<&str> {
    schema.get(REFERENCE)?.as_str()?.strip_prefix(PREFIX)
}

/// The definitions of the schemas taken in so far.
#[derive(Default)]
pub(crate) struct Definitions(Map<String, Value>);

impl Definitions {
    /// Takes the definitions out of the whole schema `document` and gives the schema that refers to them here. A type
    /// that has the name of another one held already, as two devices may each have a `Config`, gets a number.
    pub(crate) fn take(&mut self, mut document: Value) -> Value {
        let Some(fields) = document.as_object_mut() else {
            return document;
        };
        fields.shift_remove("$schema");
        let Some(Value::Object(mut own)) = fields.shift_remove("$defs") else {
            return document;
        };
        let renamed = self.renamed(&own);
        for (name, mut held) in core::mem::take(&mut own) {
            rename(&mut held, &renamed);
            let name = renamed.iter().find(|(old, _)| *old == name).map_or(name, |(_, new)| new.clone());
            self.0.entry(name).or_insert(held);
        }
        rename(&mut document, &renamed);
        document
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    /// Those called `names` alone.
    ///
    /// # Errors
    ///
    /// None is called so.
    pub(crate) fn only(&self, names: &[&str]) -> Result<Map<String, Value>, FaceError> {
        let of = |name: &&str| Some(((*name).to_owned(), self.get(name)?.clone()));
        let found = names.iter().map(of).collect::<Option<_>>();
        found.ok_or(FaceError::Request("`types` names a type that the commands of `path` or `paths` do not have"))
    }

    pub(crate) fn into_map(self) -> Map<String, Value> {
        self.0
    }

    /// The names in `own` that mean another type here, and each one's new name. A type that refers to a renamed one
    /// is another type too.
    fn renamed(&self, own: &Map<String, Value>) -> Vec<(String, String)> {
        let mut others: BTreeSet<&str> = BTreeSet::new();
        loop {
            let before = others.len();
            for (name, held) in own {
                let is_other = self.0.get(name).is_some_and(|here| here != held || refers(held, &others));
                if is_other {
                    others.insert(name);
                }
            }
            if others.len() == before {
                break;
            }
        }
        let free = |name: &str| {
            (2..=u32::MAX)
                .map(|number| format!("{name}_{number}"))
                .find(|new| !self.0.contains_key(new) && !own.contains_key(new))
        };
        others.into_iter().filter_map(|name| Some((name.to_owned(), free(name)?))).collect()
    }
}

/// Whether `schema` refers to one of `names`.
fn refers(schema: &Value, names: &BTreeSet<&str>) -> bool {
    if referred(schema).is_some_and(|name| names.contains(name)) {
        return true;
    }
    match schema {
        Value::Array(items) => items.iter().any(|item| refers(item, names)),
        Value::Object(fields) => fields.values().any(|field| refers(field, names)),
        _ => false,
    }
}

/// Gives each reference in `schema` to an old name its new one.
fn rename(schema: &mut Value, names: &[(String, String)]) {
    if names.is_empty() {
        return;
    }
    if let Some((_, new)) = referred(schema).and_then(|name| names.iter().find(|(old, _)| old == name)) {
        schema[REFERENCE] = json!(format!("{PREFIX}{new}"));
    }
    match schema {
        Value::Array(items) => items.iter_mut().for_each(|item| rename(item, names)),
        Value::Object(fields) => fields.values_mut().for_each(|field| rename(field, names)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_two_schemas_share_is_held_once() {
        let document = json!({ "$ref": "#/$defs/A", "$defs": { "A": { "type": "integer" } } });
        let mut all = Definitions::default();
        assert_eq!(all.take(document.clone()), json!({ "$ref": "#/$defs/A" }));
        assert_eq!(all.take(document), json!({ "$ref": "#/$defs/A" }));
        assert_eq!(all.into_map().len(), 1);
    }

    #[test]
    fn another_type_of_the_same_name_gets_a_number_and_so_does_what_refers_to_it() {
        let of = |leaf: &str| json!({ "$ref": "#/$defs/A", "$defs": { "A": { "items": { "$ref": "#/$defs/B" } }, "B": { "type": leaf } } });
        let mut all = Definitions::default();
        all.take(of("integer"));
        assert_eq!(all.take(of("string")), json!({ "$ref": "#/$defs/A_2" }));
        assert_eq!(all.get("A_2"), Some(&json!({ "items": { "$ref": "#/$defs/B_2" } })));
        assert_eq!(all.get("B_2"), Some(&json!({ "type": "string" })));
        assert_eq!(all.get("B"), Some(&json!({ "type": "integer" })));
    }
}
