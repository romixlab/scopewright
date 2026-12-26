//! Settings by group as JSON objects, each with only the fields a person set. A field that is not set comes from the layer
//! below, the module's own at the end.

use serde_json::{Map, Value};

/// The fields set, by settings group.
pub type Groups = Map<String, Value>;

/// A field: the settings group it is of, and its name with those of the structs around it, the outer first.
pub type Field<'a> = (&'a str, &'a [String]);

/// The value `groups` set for `field`.
pub fn get<'g>(groups: &'g Groups, (group, path): Field<'_>) -> Option<&'g Value> {
    path.iter().try_fold(groups.get(group)?, |value, name| value.get(name.as_str()))
}

/// Sets `field` in `groups`, or leaves it to the layer below. A struct and a group without a field are gone.
pub fn set(groups: &mut Groups, (group, path): Field<'_>, value: Option<Value>) {
    let mut names = vec![group];
    names.extend(path.iter().map(String::as_str));
    put(groups, &names, value);
}

fn put(object: &mut Groups, names: &[&str], value: Option<Value>) {
    let [name, inner @ ..] = names else { return };
    match (inner, value) {
        ([], Some(value)) => {
            object.insert((*name).to_owned(), value);
        }
        ([], None) => {
            object.shift_remove(*name);
        }
        (_, value) => {
            if value.is_some() && !object.get(*name).is_some_and(Value::is_object) {
                object.insert((*name).to_owned(), Value::Object(Map::new()));
            }
            let Some(Value::Object(fields)) = object.get_mut(*name) else {
                return;
            };
            put(fields, inner, value);
            if fields.is_empty() {
                object.shift_remove(*name);
            }
        }
    }
}

/// The fields `groups` hold for `group` that are none of `known`, nor a struct around one: those of another version of
/// the module.
pub fn unknown(groups: &Groups, group: &str, known: &[&[String]]) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    if let Some(Value::Object(fields)) = groups.get(group) {
        search(fields, known, &mut Vec::new(), &mut found);
    }
    found
}

/// Adds the fields of `fields`, which lies at `at`, that are none of `known` to `found`. It goes only as deep as `known`.
fn search(fields: &Groups, known: &[&[String]], at: &mut Vec<String>, found: &mut Vec<Vec<String>>) {
    for (name, value) in fields {
        at.push(name.clone());
        let around = known.iter().any(|path| path.len() > at.len() && path.starts_with(at));
        match value {
            Value::Object(inner) if around => search(inner, known, at, found),
            _ if around || known.contains(&at.as_slice()) => {}
            _ => found.push(at.clone()),
        }
        at.pop();
    }
}

/// `groups` as the commands take them.
pub fn text(groups: &Groups) -> String {
    if groups.is_empty() {
        return String::new();
    }
    Value::Object(groups.clone()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn groups(value: Value) -> Groups {
        match value {
            Value::Object(groups) => groups,
            other => panic!("no object: {other}"),
        }
    }

    fn path(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_group_without_a_field_is_gone() {
        let mut own = Groups::new();
        let separator = path(&["separator"]);
        set(&mut own, ("eventfull.csv", &separator), Some(json!("Tab")));
        assert_eq!(text(&own), r#"{"eventfull.csv":{"separator":"Tab"}}"#);
        set(&mut own, ("eventfull.csv", &separator), None);
        assert_eq!(text(&own), "");
    }

    #[test]
    fn a_field_of_a_struct_is_set_alone() {
        let mut own = Groups::new();
        let (over, under) = (path(&["limits", "over"]), path(&["limits", "under"]));
        set(&mut own, ("test.module", &over), Some(json!("5 V")));
        set(&mut own, ("test.module", &under), Some(json!("1 V")));
        assert_eq!(get(&own, ("test.module", &over)), Some(&json!("5 V")));
        set(&mut own, ("test.module", &over), None);
        assert_eq!(Value::Object(own), json!({ "test.module": { "limits": { "under": "1 V" } } }));
    }

    #[test]
    fn taking_back_what_is_not_set_changes_nothing() {
        let mut own = Groups::new();
        set(&mut own, ("test.module", &path(&["limits", "over"])), None);
        assert!(own.is_empty(), "nothing was made");
    }

    #[test]
    fn a_field_no_module_has_is_found_at_any_depth() {
        let kept = groups(json!({ "test.module": { "limits": { "over": 1, "gone": 2 }, "old": { "a": 1 }, "mode": { "b": 1 } } }));
        let (over, mode) = (path(&["limits", "over"]), path(&["mode"]));
        let found = unknown(&kept, "test.module", &[&over, &mode]);
        assert_eq!(found, [path(&["limits", "gone"]), path(&["old"])]);
    }
}
