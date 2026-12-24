//! How exported files are written where the project, or the export itself, sets nothing of its own (FILE-15).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How exported files are written where the project sets nothing of its own.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct ExportsSettings {
    /// The settings of exports by the id of their group, as `[exports.groups."eventfull.csv"]` with `separator =
    /// "semicolon"`. The groups and their fields come from the export modules; one left out is the module's default.
    pub groups: BTreeMap<String, serde_json::Value>,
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
}
