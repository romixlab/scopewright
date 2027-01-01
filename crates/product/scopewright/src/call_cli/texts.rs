//! What a call prints: the result as JSON, the list of the commands, and the help of one. The texts are the API's own, as the
//! tools `list` and `describe` give them.

use crate::agent::{Agent, strange};
use crate::told::Told;
use core::fmt::Write as _;
use serde_json::{Map, Value};
use vc_ui::{Exit, ExitError, Paint, escape};

/// Most pages of the list that are read.
const PAGES_MAX: usize = 1_000;

/// `value` as JSON: on one line, or indented for a person at a terminal.
pub(super) fn json(value: &Value, is_for_person: bool) -> String {
    let text = if is_for_person { format!("{value:#}") } else { value.to_string() };
    // serde_json leaves these control characters as they are, and a terminal may act on them; they stand only in strings
    let mut safe = String::with_capacity(text.len());
    for char in text.chars() {
        match char {
            '\u{7f}'..='\u{9f}' => {
                let _never_fails = write!(safe, "\\u{:04x}", u32::from(char));
            }
            _ => safe.push(char),
        }
    }
    safe
}

/// Puts `picture`, the base64 of a PNG file, where `value` has an empty one: the tool gives the two apart.
pub(super) fn put_picture(value: &mut Value, picture: String) {
    let holder = if value.get("png").is_some() {
        Some(value)
    } else {
        value.get_mut("picture")
    };
    if let Some(png) = holder.and_then(|holder| holder.get_mut("png")) {
        *png = Value::String(picture);
    }
}

/// The commands of the app that `agent` is connected to, with `filter` in path or help, a line each.
pub(super) async fn list(agent: &mut Agent, filter: Option<&str>, told: &Told<'_>) -> Result<String, ExitError> {
    let filter = filter.unwrap_or_default().to_lowercase();
    let (mut lines, mut page) = (Vec::new(), Map::new());
    for _ in 0..PAGES_MAX {
        let reply = agent.tool("list", ("list", page.clone()), told).await?;
        let commands = reply.json["commands"].as_array().ok_or_else(|| strange("list"))?;
        lines.extend(
            commands
                .iter()
                .filter(|command| holds(command, &filter))
                .map(|command| line(command, Paint::stdout())),
        );
        let Some(next) = reply.json["next"].as_str() else {
            if lines.is_empty() {
                return Err(Exit::FAILURE.error(format!("no command has {filter} in its path or help")));
            }
            return Ok(lines.join("\n"));
        };
        page.insert("after".to_owned(), next.into());
    }
    Err(strange("list"))
}

/// Whether `command`, an entry of the list, has the lowercase text `filter` in its path or summary.
fn holds(command: &Value, filter: &str) -> bool {
    ["path", "summary"]
        .iter()
        .any(|key| command[*key].as_str().is_some_and(|text| text.to_lowercase().contains(filter)))
}

/// `command`, an entry of the list, on a line: its path, what else than a command it is, and its summary.
fn line(command: &Value, paint: Paint) -> String {
    let text = |key: &str| escape(command[key].as_str().unwrap_or_default()).into_owned();
    let mut line = paint.id(&text("path"));
    let kind = text("kind");
    if kind != "method" {
        let _never_fails = write!(line, " {}", paint.dim(&format!("({kind})")));
    }
    for about in [text("summary"), text("not_built")].iter().filter(|about| !about.is_empty()) {
        let _never_fails = write!(line, "  {about}");
    }
    line
}

/// The help of a command from `described`, what the tool `describe` answers: its path and description first, then each part.
pub(super) fn help(described: &Value, paint: Paint) -> String {
    let text = |key: &str| described[key].as_str().unwrap_or_default();
    let mut help = paint.id(&escape(text("path")));
    for line in text("description").lines() {
        let _never_fails = write!(help, "\n  {}", escape(line));
    }
    let parts = described.as_object().into_iter().flatten();
    // the tool is this command's own business
    for (key, part) in parts.filter(|(key, _)| !["path", "description", "tool"].contains(&key.as_str())) {
        let _never_fails = write!(help, "\n\n{}", escape(key));
        for line in lines_of(part) {
            let _never_fails = write!(help, "\n  {}", escape(&line));
        }
    }
    help
}

/// A part of a description as lines: a text, a list on one line, or a line for each name of an object.
fn lines_of(part: &Value) -> Vec<String> {
    let plain = |value: &Value| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    match part {
        Value::Array(all) => vec![all.iter().map(plain).collect::<Vec<_>>().join(", ")],
        Value::Object(fields) => fields.iter().map(|(name, shape)| format!("{name}: {}", plain(shape))).collect(),
        one => plain(one).lines().map(str::to_owned).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::{help, holds, json, line, put_picture};
    use serde_json::json;
    use vc_ui::Paint;

    #[test]
    fn a_result_is_json_that_no_terminal_acts_on() {
        let value = json!({ "name": "a\u{9b}2Jb\n" });
        let text = json(&value, false);
        assert_eq!(text, r#"{"name":"a\u009b2Jb\n"}"#);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).expect("JSON"), value);
        assert!(json(&value, true).contains("{\n"));
    }

    #[test]
    fn a_picture_goes_where_the_empty_one_is() {
        let (mut whole, mut frame) = (json!({ "png": "", "about": 1 }), json!({ "at": 2, "picture": { "png": "" } }));
        put_picture(&mut whole, "iVBO".to_owned());
        put_picture(&mut frame, "iVBO".to_owned());
        assert_eq!((&whole["png"], &frame["picture"]["png"]), (&json!("iVBO"), &json!("iVBO")));
    }

    #[test]
    fn a_line_names_a_command_and_its_help() {
        let stop = json!({ "path": "capture.stop", "kind": "method", "summary": "Ends a recording." });
        assert_eq!(line(&stop, Paint::OFF), "capture.stop  Ends a recording.");
        assert!(holds(&stop, "recording") && holds(&stop, "") && !holds(&stop, "tape"));
        let samples = json!({ "path": "capture.samples", "kind": "stream" });
        assert_eq!(line(&samples, Paint::OFF), "capture.samples (stream)");
    }

    #[test]
    fn the_help_has_the_arguments_and_the_types_they_name() {
        let described = json!({
            "path": "a.b", "kind": "method", "effects": ["edit"], "tool": "execute", "description": "Does it.\nTwice.",
            "arguments": "{at: Place}", "types": { "Place": "integer" }
        });
        let text = "a.b\n  Does it.\n  Twice.\n\nkind\n  method\n\neffects\n  edit\n\narguments\n  {at: Place}\n\ntypes\n  Place: integer";
        assert_eq!(help(&described, Paint::OFF), text);
    }
}
