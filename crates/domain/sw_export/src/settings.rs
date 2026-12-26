//! The settings of an export: the module's own, the program's over them, the project's, and those of one export over all.

use crate::Modules;
use eventfull_module_api::GroupValueOwned;
use eventfull_module_host::{Dropped, GroupModel, GroupTexts, Layer, LayerText, Source};
use serde_json::Value as Json;
use sw_session_api::{EXPORT_DEFAULTS_MAX, EXPORT_SETTINGS_MAX, ExportDefaultsOwned, ExportRefused};
use sw_settings::ExportsSettings;
use ww_api::prelude::MaxLen;
use ww_json::Codec;
use ww_json::toml_edit::{Array, InlineTable, Item, Table, Value as Toml};

/// The settings above a module's own, weakest first.
#[derive(Debug, Clone, Copy, Default)]
pub struct Layers<'a> {
    /// The program's; `None`: it changes nothing.
    pub program: Option<&'a ExportsSettings>,
    /// The project's, a JSON object by group; empty for none.
    pub project: &'a str,
    /// Those of this export, the same.
    pub export: &'a str,
}

/// The values of groups, and by group the fields not taken.
pub(crate) type Merged = (Vec<GroupValueOwned>, Vec<(String, Dropped)>);

/// The value of each group of `ids` with `layers` merged over the defaults, and by group the fields not taken.
pub(crate) fn merged(groups: &[GroupModel], ids: &[String], layers: &Layers<'_>) -> Result<Merged, ExportRefused> {
    let texts = |text| GroupTexts::parse(text).map_err(|_unread| ExportRefused::Settings);
    let (project, export) = (texts(layers.project)?, texts(layers.export)?);
    let (mut values, mut dropped) = (Vec::new(), Vec::new());
    for group in groups.iter().filter(|group| ids.iter().any(|id| id == group.id())) {
        let table = layers.program.and_then(|program| program_table(program, group.id()));
        let above = [
            table.as_ref().map(|table| (Source::Program, LayerText::Toml(table))),
            project.get(group.id()).map(|text| (Source::Project, LayerText::Json(text))),
            export.get(group.id()).map(|text| (Source::Use, LayerText::Json(text))),
        ];
        let above: Vec<Layer<'_>> = above.into_iter().flatten().map(|(source, text)| Layer { source, text }).collect();
        let merged = group.merge(&above).map_err(|_unread| ExportRefused::Settings)?;
        values.push(GroupValueOwned { group: group.id().to_owned(), value: merged.bytes });
        dropped.extend(merged.dropped.into_iter().map(|field| (group.id().to_owned(), field)));
    }
    Ok((values, dropped))
}

/// `settings` where it is a JSON object by group and each group a module of `modules` has reads; an object without a group
/// as an empty text.
///
/// # Errors
///
/// [ExportRefused::Settings].
pub fn checked(
    modules: &Modules,
    settings: MaxLen<String, EXPORT_SETTINGS_MAX>,
) -> Result<MaxLen<String, EXPORT_SETTINGS_MAX>, ExportRefused> {
    let ids: Vec<String> = modules.groups().map(|group| group.id().to_owned()).collect();
    let groups: Vec<GroupModel> = modules.groups().cloned().collect();
    merged(&groups, &ids, &Layers { project: &settings, ..Layers::default() })?;
    let none = GroupTexts::parse(&settings) == Ok(GroupTexts::default());
    Ok(if none { MaxLen::default() } else { settings })
}

/// The layers below the one a call gives, as the command answers them: `program`'s over those of `modules`, and the
/// `project`'s as it is.
///
/// # Errors
///
/// [ExportRefused::Settings] for settings of the program or a module that do not read.
pub fn defaults(
    modules: &Modules,
    program: &ExportsSettings,
    project: MaxLen<String, EXPORT_SETTINGS_MAX>,
) -> Result<ExportDefaultsOwned, ExportRefused> {
    let mut own = serde_json::Map::new();
    let mut changed = GroupTexts::default();
    for group in modules.groups() {
        let codec = Codec::new(group.bundle());
        let json = codec.to_json(group.defaults(), group.ty()).map_err(|_unread| ExportRefused::Settings)?;
        own.insert(group.id().to_owned(), json);
        let Some(table) = program_table(program, group.id()) else {
            continue;
        };
        let layer = Layer { source: Source::Program, text: LayerText::Toml(&table) };
        let set = group.merge(&[layer]).and_then(|merged| group.write_json(None, group.defaults(), &merged.value));
        let set = set.map_err(|_unread| ExportRefused::Settings)?;
        changed.set(group.id(), set).map_err(|_unread| ExportRefused::Settings)?;
    }
    let text = |text: String| MaxLen::<String, EXPORT_DEFAULTS_MAX>::new(text).ok().ok_or(ExportRefused::Settings);
    Ok(ExportDefaultsOwned {
        module: text(Json::Object(own).to_string())?,
        program: text(changed.to_text())?,
        project,
    })
}

/// `settings`, a JSON object by group, as one TOML value: how a project keeps them.
///
/// # Errors
///
/// [ExportRefused::Settings] for a text that is no JSON object, or holds a number TOML has no place for.
pub fn to_toml(settings: &str) -> Result<String, ExportRefused> {
    let value: Json = serde_json::from_str(settings).map_err(|_unread| ExportRefused::Settings)?;
    if !value.is_object() {
        return Err(ExportRefused::Settings);
    }
    toml(&value).map(|value| value.to_string()).ok_or(ExportRefused::Settings)
}

/// The program's settings of group `id` as the table of the settings file they were read from.
fn program_table(program: &ExportsSettings, id: &str) -> Option<Table> {
    let Json::Object(fields) = program.groups.get(id)? else {
        return None;
    };
    let fields = fields.iter().filter_map(|(name, value)| Some((name.as_str(), Item::Value(toml(value)?))));
    Some(fields.collect())
}

/// `value` as TOML, which it was read from; `None` for a null, which TOML does not have.
fn toml(value: &Json) -> Option<Toml> {
    Some(match value {
        Json::Null => return None,
        Json::Bool(yes) => (*yes).into(),
        Json::Number(number) => match number.as_i64() {
            Some(whole) => whole.into(),
            None => number.as_f64()?.into(),
        },
        Json::String(text) => text.as_str().into(),
        Json::Array(items) => Toml::Array(items.iter().filter_map(toml).collect::<Array>()),
        Json::Object(fields) => {
            let fields = fields.iter().filter_map(|(name, value)| Some((name.as_str(), toml(value)?)));
            Toml::InlineTable(fields.collect::<InlineTable>())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_export_module::settings::{CsvSettings, Separator, TextSettings, ValueSettings};
    use std::collections::BTreeMap;

    #[test]
    fn settings_become_toml_and_nothing_else_does() {
        let text = to_toml(r#"{"eventfull.csv":{"separator":"Tab","head":true,"left_out":null}}"#).expect("an object");
        let read: ww_json::toml_edit::DocumentMut = format!("value = {text}").parse().expect("TOML");
        let csv = &read["value"]["eventfull.csv"];
        assert_eq!(csv["separator"].as_str(), Some("Tab"));
        assert_eq!(csv["head"].as_bool(), Some(true));
        assert!(csv.get("left_out").is_none());
        for wrong in ["", "3", "[]", "{"] {
            assert_eq!(to_toml(wrong), Err(ExportRefused::Settings), "{wrong:?}");
        }
    }

    /// The program's settings of `text`, a TOML file's groups given as JSON.
    fn program(groups: Json) -> ExportsSettings {
        ExportsSettings {
            groups: serde_json::from_value::<BTreeMap<_, _>>(groups).expect("groups"),
            ..ExportsSettings::default()
        }
    }

    fn csv(layers: &Layers<'_>) -> Result<crate::Chosen, ExportRefused> {
        Modules::built_in().expect("built in").choose("tech.vhrd.scopewright/csv", layers)
    }

    #[test]
    fn a_setting_of_the_export_goes_before_the_projects_and_that_before_the_programs() {
        let program = program(serde_json::json!({
            "eventfull.csv": { "separator": "semicolon" },
            "eventfull.text": { "decimal_sign": "comma", "line_end": "cr_lf" },
            "eventfull.values": { "decimals": 3 },
        }));
        let layers = Layers {
            program: Some(&program),
            project: r#"{"eventfull.csv": {"separator": "Tab"}, "eventfull.values": {"decimals": 5}}"#,
            export: r#"{"eventfull.values": {"decimals": null}}"#,
        };
        let chosen = csv(&layers).expect("settings");
        assert_eq!(chosen.group::<CsvSettings>().separator, Separator::Tab, "the project's");
        assert_eq!(chosen.group::<ValueSettings>().decimals, None, "the export's");
        let text = TextSettings {
            decimal_sign: eventfull_export_module::settings::DecimalSign::Comma,
            line_end: eventfull_export_module::settings::LineEnd::CrLf,
        };
        assert_eq!(chosen.group::<TextSettings>(), text, "the program's");
        assert!(chosen.dropped().is_empty(), "{:?}", chosen.dropped());
    }

    #[test]
    fn a_value_of_a_newer_version_is_named_and_the_layer_below_counts() {
        let layers = Layers {
            project: r#"{"eventfull.csv": {"separator": "Pipe"}}"#,
            ..Layers::default()
        };
        let chosen = csv(&layers).expect("settings");
        assert_eq!(chosen.group::<CsvSettings>().separator, Separator::Comma);
        let [(group, field)] = chosen.dropped() else {
            panic!("one: {:?}", chosen.dropped())
        };
        assert_eq!((group.as_str(), field.field.as_str()), ("eventfull.csv", "separator"));
    }

    #[test]
    fn settings_that_are_no_object_by_group_are_refused() {
        for text in ["[]", "{\"eventfull.csv\": 3}", "{"] {
            let refused = csv(&Layers { export: text, ..Layers::default() }).err();
            assert_eq!(refused, Some(ExportRefused::Settings), "{text}");
        }
    }

    #[test]
    fn the_defaults_name_every_field_and_what_the_program_changes() {
        let modules = Modules::built_in().expect("built in");
        let program = program(serde_json::json!({ "eventfull.csv": { "separator": "semicolon" }, "tech.vhrd.gone": { "a": 1 } }));
        let project = MaxLen::new(r#"{"tech.vhrd.gone": {"b": 2}}"#.to_owned()).expect("short");
        let given = defaults(&modules, &program, project).expect("defaults");
        let read = |text: &str| serde_json::from_str::<Json>(text).expect("JSON");
        assert_eq!(read(&given.module)["eventfull.csv"], serde_json::json!({ "separator": "Comma" }));
        assert_eq!(read(&given.program), serde_json::json!({ "eventfull.csv": { "separator": "Semicolon" } }));
        assert_eq!(given.project.as_str(), r#"{"tech.vhrd.gone": {"b": 2}}"#, "kept for a module that is not here");
    }
}
