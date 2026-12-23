//! The `guide` tool (AI-31): the topics of [sw_api::guide], each with its worked calls, read when a job needs it.

use crate::FaceError;
use crate::server::tool;
use rmcp::model::{Tool as McpTool, ToolAnnotations};
use serde_json::{Map, Value, json};
use sw_api::guide::{TOPICS, topic};

/// The text of the topic `args` name; without one, a line per topic.
pub(crate) fn guide(args: &Map<String, Value>) -> Result<String, FaceError> {
    if args.keys().any(|key| key != "topic") {
        return Err(FaceError::Request("`guide` takes only `topic`"));
    }
    match args.get("topic") {
        None | Some(Value::Null) => Ok(topics()),
        Some(Value::String(name)) => topic(name).map(|topic| topic.text.to_owned()).ok_or_else(|| FaceError::Topic(topics())),
        Some(_) => Err(FaceError::Request("`topic` is a string")),
    }
}

/// The topics, a line each: name and what it tells.
fn topics() -> String {
    let lines: Vec<String> = TOPICS.iter().map(|topic| format!("{}: {}", topic.name, topic.about)).collect();
    lines.join("\n")
}

/// The `guide` tool, with the annotations of a tool that reads.
pub(crate) fn guide_tool(read: ToolAnnotations) -> McpTool {
    let names: Vec<&str> = TOPICS.iter().map(|topic| topic.name).collect();
    tool(
        "guide",
        "Worked calls for one kind of job. Read the topic before the first job of its kind; no topic lists them.",
        json!({
            "type": "object",
            "properties": { "topic": { "type": "string", "enum": names } }
        }),
        read,
    )
}
