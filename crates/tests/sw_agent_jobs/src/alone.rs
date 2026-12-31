//! Whether an agent started as a stranger: with this server and nothing of the person whose login it runs on.

use crate::log::Counted;
use serde_json::Value;

/// The name the server has for the agent.
pub const SERVER: &str = "scopewright";

/// What the agent had at its start that a stranger's would not have; empty for a stranger.
///
/// The agent's own first message tells it: its servers, tools, skills, commands and plugins. `tools` are the built-in tools it
/// was given and `has_server` whether it gets the server.
pub fn strange(counted: &Counted, tools: &[&str], has_server: bool) -> Vec<String> {
    let Some(init) = &counted.init else {
        return vec!["the agent did not tell what it started with".to_owned()];
    };
    let mut found = Vec::new();
    let servers = names(&init["mcp_servers"]);
    let wanted: &[&str] = if has_server { &[SERVER] } else { &[] };
    if servers != wanted {
        found.push(format!("servers {servers:?}"));
    }
    let own = format!("mcp__{SERVER}__");
    let more: Vec<_> = names(&init["tools"])
        .into_iter()
        .filter(|tool| !tools.contains(tool) && !tool.starts_with(&own))
        .collect();
    if !more.is_empty() {
        found.push(format!("tools {more:?}"));
    }
    for list in ["skills", "slash_commands"] {
        let has = names(&init[list]);
        if !has.is_empty() {
            found.push(format!("{list} {has:?}"));
        }
    }
    let plugins = init["plugins"].as_array().into_iter().flatten();
    let foreign: Vec<_> = plugins
        .filter(|plugin| plugin["path"] != "builtin")
        .map(|plugin| plugin["name"].to_string())
        .collect();
    if !foreign.is_empty() {
        found.push(format!("plugins {foreign:?}"));
    }
    if counted.has_hooks {
        found.push("a hook ran".to_owned());
    }
    found
}

/// The names in a list of names or of objects with a `name`.
fn names(list: &Value) -> Vec<&str> {
    let entries = list.as_array().into_iter().flatten();
    entries.filter_map(|entry| entry.as_str().or_else(|| entry["name"].as_str())).collect()
}

#[cfg(test)]
mod tests {
    use super::strange;
    use crate::log::Counted;
    use serde_json::{Value, json};

    fn started(init: Value) -> Counted {
        Counted { init: Some(init), ..Counted::default() }
    }

    #[test]
    fn a_stranger_has_the_server_and_built_in_tools_alone() {
        let init = json!({ "mcp_servers": [{ "name": "scopewright", "status": "connected" }],
            "tools": ["Read", "mcp__scopewright__guide"], "skills": [], "slash_commands": [], "plugins": [{ "name": "a", "path": "builtin" }] });
        assert_eq!(strange(&started(init), &["Read"], true), [""; 0]);
    }

    #[test]
    fn what_the_person_has_is_named() {
        let init = json!({ "mcp_servers": [{ "name": "mail" }], "tools": ["Bash"], "skills": ["review"], "slash_commands": [],
            "plugins": [{ "name": "own", "path": "/home/p" }] });
        let mut counted = started(init);
        counted.has_hooks = true;
        assert_eq!(strange(&counted, &["Read"], true).len(), 5);
        assert_eq!(strange(&Counted::default(), &[], true).len(), 1, "a silent agent is no stranger");
    }
}
