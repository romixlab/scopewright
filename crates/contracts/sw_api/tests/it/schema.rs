//! The working JSON Schema snapshots: `sw_api/schema/unreleased.json` describes every command,
//! `sw_api_types/schema/unreleased.json` the shared types. Both are what `ww_json` accepts. `UPDATE_SNAPSHOTS=1`
//! writes them; a release numbers them (`crate::release`).

use crate::model::{bundle, items, scopewright_types};
use crate::release::UNRELEASED;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use ww_json::schema::{item_schemas, type_schema};
use ww_self::TypeOwned;

const SCHEMA_DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";
const TYPES_DESCRIPTION: &str =
    "Types every area of the command API shares: ids, session time, targets, selection, actors, policies, approvals, errors";

/// The name `def` has in `defs`: its own, or with a number where a type of another crate has that one already, as
/// `Condition` and `Condition_2`.
fn free_name(name: &str, def: &Value, defs: &BTreeMap<String, Value>) -> String {
    let numbered = (2..).map(|nth| format!("{name}_{nth}"));
    let mut names = core::iter::once(name.to_owned()).chain(numbered);
    names.find(|name| defs.get(name).is_none_or(|known| known == def)).expect("the numbers do not end")
}

/// Points each `$ref` of `schema` to the new name of its definition.
fn rename(schema: &mut Value, names: &BTreeMap<String, String>) {
    match schema {
        Value::Object(object) => {
            if let Some(Value::String(at)) = object.get_mut("$ref")
                && let Some(new) = at.strip_prefix("#/$defs/").and_then(|name| names.get(name))
            {
                *at = format!("#/$defs/{new}");
            }
            object.values_mut().for_each(|part| rename(part, names));
        }
        Value::Array(parts) => parts.iter_mut().for_each(|part| rename(part, names)),
        _ => {}
    }
}

/// Moves a schema's `$defs` into `defs`, which the whole document shares; a name never stands for two schemas.
fn hoist(mut schema: Value, defs: &mut BTreeMap<String, Value>) -> Value {
    let own = schema.get("$defs").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut names = BTreeMap::new();
    // a definition is compared with its references renamed, which can give it a name of its own again
    for _turn in 0..=own.len() {
        let named = own.iter().map(|(name, def)| {
            let mut def = def.clone();
            rename(&mut def, &names);
            (name.clone(), free_name(name, &def, defs))
        });
        let next: BTreeMap<String, String> = named.filter(|(name, new)| name != new).collect();
        if next == names {
            break;
        }
        names = next;
    }
    rename(&mut schema, &names);
    let object = schema.as_object_mut().expect("a schema is an object");
    object.remove("$schema");
    if let Some(Value::Object(own)) = object.remove("$defs") {
        for (name, def) in own {
            let name = names.get(&name).cloned().unwrap_or(name);
            if let Some(known) = defs.get(&name) {
                assert_eq!(known, &def, "two schemas named {name}");
            }
            defs.insert(name, def);
        }
    }
    schema
}

fn api_document() -> Value {
    let bundle = bundle();
    let mut defs = BTreeMap::new();
    let mut entries = Map::new();
    for (path, item) in items(bundle) {
        let schemas = item_schemas(item, bundle).unwrap_or_else(|e| panic!("{path}: {e}"));
        let mut entry = Map::new();
        if let Some(description) = schemas.description {
            entry.insert("description".to_owned(), Value::String(description));
        }
        let effects: Vec<&str> = item.effects().names().collect();
        if !effects.is_empty() {
            entry.insert("effects".to_owned(), json!(effects));
        }
        let parts = [
            ("arguments", schemas.arguments),
            ("result", schemas.result),
            ("value", schemas.value),
            ("write_error", schemas.write_error),
        ];
        for (key, schema) in parts {
            if let Some(schema) = schema {
                entry.insert(key.to_owned(), hoist(schema, &mut defs));
            }
        }
        entries.insert(path, Value::Object(entry));
    }
    json!({
        "$schema": SCHEMA_DIALECT,
        "title": "sw_api",
        "description": env!("CARGO_PKG_DESCRIPTION"),
        "items": entries,
        "$defs": defs,
    })
}

fn types_document() -> Value {
    let bundle = bundle();
    let mut defs = BTreeMap::new();
    for (idx, name, _) in scopewright_types(bundle) {
        if name.starts_with("sw_api_types::") {
            let schema = type_schema(&TypeOwned::OutOfLine { type_idx: idx.into() }, bundle).unwrap_or_else(|e| panic!("{name}: {e}"));
            hoist(schema, &mut defs);
        }
    }
    json!({
        "$schema": SCHEMA_DIALECT,
        "title": "sw_api_types",
        "description": TYPES_DESCRIPTION,
        "$defs": defs,
    })
}

/// A snapshot's text, as every snapshot file holds it.
pub fn snapshot_text(document: &Value) -> String {
    serde_json::to_string_pretty(document).expect("JSON writes") + "\n"
}

/// Compares `document` with the snapshot at `path`, or writes it there when `UPDATE_SNAPSHOTS` is set.
fn snapshot(path: &Path, document: &Value) {
    let text = snapshot_text(document);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(path, &text).expect("the snapshot writes");
        return;
    }
    let kept =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}; `UPDATE_SNAPSHOTS=1 just test` writes it", path.display()));
    assert!(
        kept == text,
        "{} differs from the model: write it with `UPDATE_SNAPSHOTS=1 cargo nextest run -p sw_api -E 'test(schema)'`; \
         VERSION and schema/v{{N}}.json move only at a release (`just release-files`)",
        path.display()
    );
}

#[test]
fn the_command_schema_matches_its_snapshot() {
    snapshot(&Path::new(env!("CARGO_MANIFEST_DIR")).join(UNRELEASED), &api_document());
}

#[test]
fn the_shared_types_schema_matches_its_snapshot() {
    snapshot(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../sw_api_types").join(UNRELEASED), &types_document());
}

#[test]
fn every_command_has_a_description_and_effects() {
    let document = api_document();
    for (path, entry) in document["items"].as_object().expect("items are an object") {
        if path.ends_with("_keys") {
            continue;
        }
        assert!(entry.get("description").is_some(), "{path} has no description");
        if entry.get("arguments").is_some() {
            assert!(entry.get("effects").is_some(), "{path} has no effects");
        }
    }
}
