//! What a layout written by somebody else may not bring: a program, and a project that is not open.

use crate::{Arrangement, Layout};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The type of an agent's or a shell's terminal tile.
pub const AGENT_TILE: &str = "AgentWidget";

/// Takes out of `layout`, read from a text, what only the person opens, and gives the projects whose windows it left out.
///
/// - A terminal that `now`, the arrangement shown, has stays as it is there, whatever the text says of its program. Any other
///   one becomes a stopped tile with its preset alone: nothing starts in it, and no command comes along.
/// - A window of a project stays when that is one of `open`, the paths of the open projects.
pub fn make_safe(layout: &mut Layout, now: &Arrangement, open: &[String]) -> Vec<String> {
    let mut running = BTreeMap::new();
    each_terminal(now, &mut |terminal: &Map<String, Value>| {
        running.extend(tile_of(terminal).map(|tile| (tile, terminal.clone())));
    });
    stop_others(&mut layout.shell, &mut running);
    let mut left_out = Vec::new();
    if let Some(windows) = layout.shell.get_mut("windows").and_then(Value::as_array_mut) {
        windows.retain(|window| {
            let project = window.get("project").and_then(Value::as_str).unwrap_or_default();
            let is_open = open.iter().any(|open| open == project);
            if !is_open {
                left_out.push(project.to_owned());
            }
            is_open
        });
    }
    left_out
}

/// The text of the number under which the app knows the terminal that `fields` are of; `None` before its first start.
fn tile_of(fields: &Map<String, Value>) -> Option<String> {
    fields.get("tile").filter(|tile| !tile.is_null()).map(Value::to_string)
}

fn is_terminal(fields: &Map<String, Value>) -> bool {
    fields.get("type").is_some_and(|name| name == AGENT_TILE)
}

fn each_terminal(value: &Value, found: &mut impl FnMut(&Map<String, Value>)) {
    match value {
        Value::Array(all) => all.iter().for_each(|value| each_terminal(value, found)),
        Value::Object(fields) => {
            if is_terminal(fields) {
                found(fields);
            }
            fields.values().for_each(|value| each_terminal(value, found));
        }
        _ => {}
    }
}

/// Gives each terminal among `running` what it is there, once, and leaves of any other one its preset alone.
fn stop_others(value: &mut Value, running: &mut BTreeMap<String, Map<String, Value>>) {
    match value {
        Value::Array(all) => all.iter_mut().for_each(|value| stop_others(value, running)),
        Value::Object(fields) => {
            if is_terminal(fields) {
                match tile_of(fields).and_then(|tile| running.remove(&tile)) {
                    Some(open) => *fields = open,
                    None => fields.retain(|name, _| matches!(name.as_str(), "type" | "preset")),
                }
            }
            fields.values_mut().for_each(|value| stop_others(value, running));
        }
        _ => {}
    }
}
