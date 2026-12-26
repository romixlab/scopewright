//! The settings of a step: their fields as a command lists them, and those a try gives.

use crate::text::{count, is_field, plain_json, said, short};
use eventfull_module_api::{GroupValueOwned, SettingsGroupOwned};
use eventfull_module_host::{GroupModel, GroupTexts, Layer, LayerText, Source};
use serde_json::Value;
use sw_data_api::{STEP_CHOICES_MAX, SettingTakesOwned, StepSettingOwned, StepsErrorOwned};
use sw_tree::form::Hint;
use sw_tree::{Field, Group};
use ww_api::prelude::MaxLen;
use ww_json::Codec;
use ww_self::ApiBundleOwned;

/// `why` the field at `field` of `group` cannot be used; an empty one is the whole group.
pub(crate) fn unusable(group: &str, field: &str, why: &str) -> StepsErrorOwned {
    StepsErrorOwned::Setting { group: said(group), field: said(field), says_reason: said(why) }
}

/// The fields of `groups`, group by group, a struct within a group as its own fields. One whose name is no plain word is left
/// out.
pub(crate) fn rows(groups: &[&SettingsGroupOwned]) -> Result<Vec<StepSettingOwned>, StepsErrorOwned> {
    let mut rows = Vec::new();
    for described in groups {
        let refused = |why: String| unusable(&described.id, "", &why);
        let model = GroupModel::read(described).map_err(|error| refused(error.to_string()))?;
        let defaults = Codec::new(model.bundle()).strict_units().to_json(model.defaults(), model.ty());
        let defaults = defaults.map_err(|error| refused(error.to_string()))?;
        let (group, bundle) = Group::described(&described.model).map_err(|error| refused(error.to_string()))?;
        Fields { id: &described.id, bundle: &bundle, rows: &mut rows }.add(&group, "", &defaults);
    }
    Ok(rows)
}

/// Whether the step of the settings `groups` has the field `field` of `group`; an empty one is the whole group. A module may
/// name anything.
pub(crate) fn has(groups: &[&SettingsGroupOwned], group: &str, field: &str) -> bool {
    let Some(described) = groups.iter().find(|described| described.id == group) else {
        return false;
    };
    field.is_empty() || rows(&[*described]).is_ok_and(|rows| rows.iter().any(|row| row.field.as_str() == field))
}

/// The fields of one settings group as they are gathered.
struct Fields<'a> {
    id: &'a str,
    bundle: &'a ApiBundleOwned,
    rows: &'a mut Vec<StepSettingOwned>,
}

impl Fields<'_> {
    /// Adds the fields of `group`, which lies at the path `around` and has the values `defaults`.
    fn add(&mut self, group: &Group, around: &str, defaults: &Value) {
        for ((name, field), (_, about)) in group.fields.iter().zip(group.defs()) {
            let path = if around.is_empty() {
                name.clone()
            } else {
                format!("{around}.{name}")
            };
            let default = defaults.get(name).unwrap_or(&Value::Null);
            if let Field::Group(inner) = field
                && inner.named
            {
                self.add(inner, &path, default);
                continue;
            }
            if !is_field(&path) {
                // its default holds, and nobody reads the name as a word of the app
                continue;
            }
            let inner = match field {
                Field::Maybe { some_ty, .. } => Field::new(some_ty, self.bundle).ok(),
                _ => None,
            };
            self.rows.push(StepSettingOwned {
                group: short(self.id),
                field: short(&path),
                says_about: said(&about),
                takes: takes(inner.as_ref().unwrap_or(field)),
                is_optional: matches!(field, Field::Maybe { .. }),
                says_default: MaxLen::new(plain_json(&default.to_string())).ok(),
            });
        }
    }
}

/// What a command gives for `field`.
fn takes(field: &Field) -> SettingTakesOwned {
    match field {
        Field::Bool(_) => SettingTakesOwned::Switch,
        Field::Choice(choice) => {
            let choices: Vec<_> = choice.variants().take(STEP_CHOICES_MAX).map(said).collect();
            let left_out = count(choice.variants().count() - choices.len());
            let says_choices = MaxLen::new(choices).expect("at most as many were taken");
            SettingTakesOwned::Choice { says_choices, left_out }
        }
        Field::Text { hint: Hint { unit, range, .. }, .. } => SettingTakesOwned::Value { says_unit: said(unit), says_range: said(range) },
        Field::Group(_) | Field::Maybe { .. } => SettingTakesOwned::Value { says_unit: MaxLen::default(), says_range: MaxLen::default() },
    }
}

/// The settings of a step as they count, the defaults among them.
pub(crate) struct Counted {
    /// The value of each group, as the module takes it.
    pub(crate) values: Vec<GroupValueOwned>,
    /// All of them as a JSON object by group and field; `None` where one cannot be written so.
    pub(crate) json: Option<String>,
}

/// The settings `text`, a JSON object by group and field, over the defaults of `groups`, as the module takes them. One field
/// that does not count refuses all.
pub(crate) fn chosen(groups: &[&SettingsGroupOwned], text: &str) -> Result<Counted, StepsErrorOwned> {
    let unread = |why: &str| StepsErrorOwned::Settings { why: said(why) };
    let given = GroupTexts::parse(text).map_err(|error| unread(&error.to_string()))?;
    if !text.trim().is_empty() {
        let all: serde_json::Map<String, Value> = serde_json::from_str(text).map_err(|error| unread(&error.to_string()))?;
        if let Some(other) = all.keys().find(|id| !groups.iter().any(|group| group.id == **id)) {
            return Err(unusable(other, "", "the step has no settings group of this id"));
        }
    }
    let mut values = Vec::new();
    let mut json = Some(serde_json::Map::new());
    for group in groups {
        let (value, written) = value(group, given.get(&group.id))?;
        values.push(value);
        json = json.zip(written).map(|(mut json, written)| {
            json.insert(group.id.clone(), written);
            json
        });
    }
    Ok(Counted {
        values,
        json: json.map(|json| plain_json(&Value::Object(json).to_string())),
    })
}

/// The value of `group` with the JSON object `text` over its defaults, as bytes and as JSON.
fn value(group: &SettingsGroupOwned, text: Option<&str>) -> Result<(GroupValueOwned, Option<Value>), StepsErrorOwned> {
    let model = GroupModel::read(group).map_err(|error| unusable(&group.id, "", &error.to_string()))?;
    let layers: Vec<Layer<'_>> = text.map(|text| Layer { source: Source::Use, text: LayerText::Json(text) }).into_iter().collect();
    let merged = model.merge(&layers).map_err(|error| unusable(&group.id, "", &error.to_string()))?;
    if let Some(dropped) = merged.dropped.first() {
        return Err(unusable(&group.id, &dropped.field, &dropped.why));
    }
    let written = Codec::new(model.bundle()).strict_units().to_json(&merged.value, model.ty()).ok();
    Ok((GroupValueOwned { group: group.id.clone(), value: merged.bytes }, written))
}
