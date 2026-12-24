//! The settings of an export by layer: what a project, the program and the modules say, and what this export changes. Each
//! is a JSON object by settings group, as the commands take it.

use serde_json::{Map, Value};
use sw_api::sw_session_api::ExportDefaultsOwned;

/// The fields set, by settings group.
pub(crate) type Groups = Map<String, Value>;

/// A field and the settings group it is of.
pub(crate) type Field = (&'static str, &'static str);

/// The layers under those of an export.
pub(crate) struct Below {
    /// Every field of every group of the modules here.
    pub(crate) module: Groups,
    /// What the program's settings change.
    pub(crate) program: Groups,
    /// What the project changes; it can name groups of modules that are not here.
    pub(crate) project: Groups,
}

impl Below {
    /// The layers a command answered.
    pub(crate) fn read(given: &ExportDefaultsOwned) -> Result<Self, serde_json::Error> {
        let read = |text: &str| {
            if text.is_empty() {
                Ok(Groups::new())
            } else {
                serde_json::from_str(text)
            }
        };
        Ok(Self {
            module: read(&given.module)?,
            program: read(&given.program)?,
            project: read(&given.project)?,
        })
    }
}

/// The value `groups` set for `field`.
pub(crate) fn get(groups: &Groups, (group, field): Field) -> Option<&Value> {
    groups.get(group)?.get(field)
}

/// Sets `field` in `groups`, or leaves it to the layer below.
pub(crate) fn set(groups: &mut Groups, (group, field): Field, value: Option<Value>) {
    match (groups.get_mut(group), value) {
        (Some(Value::Object(fields)), Some(value)) => {
            fields.insert(field.to_owned(), value);
        }
        (_, Some(value)) => {
            groups.insert(group.to_owned(), Value::Object(Map::from_iter([(field.to_owned(), value)])));
        }
        (Some(Value::Object(fields)), None) => {
            fields.shift_remove(field);
            if fields.is_empty() {
                groups.shift_remove(group);
            }
        }
        (_, None) => {}
    }
}

/// `under` with every field `own` sets.
pub(crate) fn over(own: &Groups, under: &Groups) -> Groups {
    let mut all = under.clone();
    for (group, fields) in own {
        match (all.get_mut(group), fields) {
            (Some(Value::Object(under)), Value::Object(fields)) => {
                under.extend(fields.iter().map(|(name, value)| (name.clone(), value.clone())));
            }
            _ => {
                all.insert(group.clone(), fields.clone());
            }
        }
    }
    all
}

/// `groups` as the commands take them.
pub(crate) fn text(groups: &Groups) -> String {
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

    #[test]
    fn a_field_goes_over_the_project_and_the_rest_stays() {
        let project = groups(json!({ "eventfull.values": { "units": "Row", "decimals": 3 }, "tech.vhrd.gone": { "a": 1 } }));
        let own = groups(json!({ "eventfull.values": { "decimals": null }, "eventfull.csv": { "separator": "Tab" } }));
        let kept = groups(json!({
            "eventfull.values": { "units": "Row", "decimals": null },
            "tech.vhrd.gone": { "a": 1 },
            "eventfull.csv": { "separator": "Tab" },
        }));
        assert_eq!(over(&own, &project), kept);
    }

    #[test]
    fn a_group_without_a_field_is_gone() {
        let mut own = Groups::new();
        set(&mut own, ("eventfull.csv", "separator"), Some(json!("Tab")));
        assert_eq!(text(&own), r#"{"eventfull.csv":{"separator":"Tab"}}"#);
        set(&mut own, ("eventfull.csv", "separator"), None);
        assert_eq!(text(&own), "");
    }
}
