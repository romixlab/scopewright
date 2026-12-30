//! The settings of a decoder or an analysis, as a command or the project gives them, over the defaults of the program.

use crate::ports::plain;
use eventfull_module_api::{GroupValueOwned, SettingsGroupOwned};
use eventfull_module_host::{GroupModel, GroupTexts, Layer, LayerText, Source};
use serde_json::{Map, Value};

/// The value of each of the groups `named` of a program with the settings `groups`: `json`, an object by group and field,
/// over the defaults. One field that does not count refuses all.
///
/// # Errors
///
/// Why they are no settings of it.
pub(crate) fn values(groups: &[SettingsGroupOwned], named: &[String], json: &str) -> Result<Vec<GroupValueOwned>, String> {
    let given = GroupTexts::parse(json).map_err(|error| error.to_string())?;
    if !json.trim().is_empty() {
        let all: Map<String, Value> = serde_json::from_str(json).map_err(|error| format!("the settings are no JSON object: {error}"))?;
        if let Some(other) = all.keys().find(|id| !named.contains(id)) {
            return Err(format!("it has no settings group \"{}\"", plain(other)));
        }
    }
    let of_group = |id: &String| {
        let group = groups.iter().find(|group| group.id == *id);
        let group = group.ok_or_else(|| format!("the program does not describe its settings group \"{}\"", plain(id)))?;
        value(group, given.get(id))
    };
    named.iter().map(of_group).collect()
}

/// The value of `group` with the JSON object `text` over its defaults.
fn value(group: &SettingsGroupOwned, text: Option<&str>) -> Result<GroupValueOwned, String> {
    let unusable = |why: &str| format!("the settings \"{}\" cannot be used: {}", plain(&group.id), plain(why));
    let model = GroupModel::read(group).map_err(|error| unusable(&error.to_string()))?;
    let layers: Vec<Layer<'_>> = text.map(|text| Layer { source: Source::Use, text: LayerText::Json(text) }).into_iter().collect();
    let merged = model.merge(&layers).map_err(|error| unusable(&error.to_string()))?;
    match merged.dropped.first() {
        Some(dropped) => Err(unusable(&format!("{}: {}", dropped.field, dropped.why))),
        None => Ok(GroupValueOwned { group: group.id.clone(), value: merged.bytes }),
    }
}

#[cfg(test)]
mod tests {
    use super::values;

    #[test]
    fn a_program_without_settings_takes_none() {
        assert_eq!(values(&[], &[], "").map(|values| values.len()), Ok(0));
        let refused = values(&[], &[], r#"{"edges":{"level":1}}"#).expect_err("it has no such group");
        assert_eq!(refused, "it has no settings group \"edges\"");
    }
}
