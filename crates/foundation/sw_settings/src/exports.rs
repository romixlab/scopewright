//! How exported files are written where the project, or the export itself, sets nothing of its own (FILE-15).

use exact_units::Secs;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How exported files are written where the project sets nothing of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ExportsSettings {
    /// The settings of exports by the id of their group, as `[exports.groups."eventfull.csv"]` with `separator =
    /// "semicolon"`. The groups and their fields come from the export modules; one left out is the module's default.
    pub groups: BTreeMap<String, serde_json::Value>,
    /// Seconds an export program may take to answer one call before it is ended. A long export is many short calls, so
    /// this is no limit on the export.
    #[schemars(with = "u32")]
    pub answer_max: Secs<u32>,
    /// Lists the programs named `scopewright-NAME` in the folders of PATH as modules too. None is started before the person
    /// allows it, except one signed by Scopewright.
    pub path_programs: bool,
}

impl Default for ExportsSettings {
    fn default() -> Self {
        Self {
            groups: BTreeMap::new(),
            answer_max: Secs::new(60),
            path_programs: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use vc_settings::Layer;

    #[test]
    fn a_file_sets_the_fields_of_groups() {
        let file = "[exports.groups.\"eventfull.csv\"]\nseparator = \"semicolon\"\n[exports.groups.\"tech.vhrd.other\"]\ndeep = { a = [1, 2.5] }\n";
        let loaded = crate::tool("0.0.0")
            .layers()
            .text(Layer::User, "/u/scopewright.toml", file)
            .load()
            .expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        let groups = loaded.settings.exports.groups;
        assert_eq!(groups["eventfull.csv"], serde_json::json!({ "separator": "semicolon" }));
        assert_eq!(
            groups["tech.vhrd.other"],
            serde_json::json!({ "deep": { "a": [1, 2.5] } }),
            "of a module not known here"
        );
    }

    #[test]
    fn a_program_has_a_minute_to_answer_unless_a_file_says_otherwise() {
        let of = |file: &str| {
            let loaded = crate::tool("0.0.0")
                .layers()
                .text(Layer::User, "/u/scopewright.toml", file)
                .load()
                .expect("it loads");
            assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
            loaded.settings.exports.answer_max.get()
        };
        assert_eq!(of("[exports.groups]\n"), 60);
        assert_eq!(of("[exports]\nanswer_max = 5\n"), 5);
    }
}
