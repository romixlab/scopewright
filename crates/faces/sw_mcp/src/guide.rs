//! The `guide` tool (AI-31): what the app can do for a job or in an area, and worked calls by topic, from [sw_guide].

use crate::FaceError;
use crate::catalogue::mark_of;
use crate::server::tool;
use rmcp::model::{Tool as McpTool, ToolAnnotations};
use serde_json::{Map, Value, json};
use sw_guide::{Ask, Commands, Door, Guide, TOPICS};

/// What `args` ask of the guide; without any, its areas and topics.
pub(crate) fn guide(args: &Map<String, Value>) -> Result<String, FaceError> {
    if args.keys().any(|key| !["find", "area", "topic"].contains(&key.as_str())) {
        return Err(FaceError::Request("`guide` takes `find`, `area` or `topic`"));
    }
    let answer = |ask| Guide::APP.answer(ask, Door::Tool).map_err(FaceError::Guide);
    match (text(args, "find")?, text(args, "area")?, text(args, "topic")?) {
        (None, None, None) => answer(Ask::All),
        (Some(job), None, None) => {
            let commands = Commands::of(&sw_commands::api(), |path| mark_of(path).is_some());
            answer(Ask::Find(job, &commands))
        }
        (None, Some(name), None) => answer(Ask::Area(name)),
        (None, None, Some(name)) => answer(Ask::Topic(name)),
        _ => Err(FaceError::Request("`guide` takes one of `find`, `area` and `topic` at a time")),
    }
}

/// The text `args` give under `key`.
fn text<'a>(args: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, FaceError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(FaceError::Request("`find`, `area` and `topic` are strings")),
    }
}

/// The `guide` tool, with the annotations of a tool that reads.
pub(crate) fn guide_tool(read: ToolAnnotations) -> McpTool {
    let names: Vec<&str> = TOPICS.iter().map(|topic| topic.name).collect();
    tool(
        "guide",
        "What the app can do, by words of a job (`find`) or `area`, or worked calls: read the `topic` before the first job \
         of its kind. Nothing given: the lists.",
        json!({
            "type": "object",
            "properties": {
                "find": { "type": "string" },
                "area": { "type": "string" },
                "topic": { "type": "string", "enum": names }
            }
        }),
        read,
    )
}
