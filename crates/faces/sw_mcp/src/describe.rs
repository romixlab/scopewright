//! The `describe` tool: commands told short, or with their whole JSON Schema (AI-40).

use crate::calls::{codec, reads_only, size_of};
use crate::catalogue::{self, Entry, NOT_BUILT, Named, Target};
use crate::definitions::Definitions;
use crate::server::tool;
use crate::{FaceError, Oversized, Root, json_text, short};
use rmcp::model::{JsonObject, Tool as McpTool, ToolAnnotations};
use serde_json::{Map, Value, json};
use sw_settings::{McpSettings, ReplySize};
use wire_weaver::CallContext;
use ww_json::schema::DIALECT;
use ww_self::ApiItemKindOwned;

/// The tool as a client lists it.
pub(crate) fn describe_tool(limits: &McpSettings, read: ToolAnnotations) -> McpTool {
    tool(
        "describe",
        "Describes commands in short: effects, docs, arguments, what `Ok` holds. `full` gives the JSON Schema and the errors' names.",
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "One command's path." },
                "paths": { "type": "array", "items": { "type": "string" }, "maxItems": limits.batch_max, "description": "Several, in one answer." },
                "full": { "type": "boolean", "description": "Every field and error with its docs, as JSON Schema." },
                "types": { "type": "array", "items": { "type": "string" }, "description": "With `full`: these types alone, such as an answer's `left_out`." }
            }
        }),
        read,
    )
}

/// What the tool is asked for.
struct Asked<'a> {
    paths: Vec<&'a str>,
    /// `paths` was given: the answer is a list, of one command too.
    is_list: bool,
    is_full: bool,
    /// The types asked for alone; empty for the commands themselves.
    types: Vec<&'a str>,
}

impl<'a> Asked<'a> {
    fn of(args: &'a JsonObject, limits: &McpSettings) -> Result<Self, FaceError> {
        const WHICH: FaceError = FaceError::Request("`describe` takes `path`, a string, or `paths`, a list of them");
        let is_full = match args.get("full") {
            None | Some(Value::Null) => false,
            Some(full) => full.as_bool().ok_or(FaceError::Request("`full` is true or false"))?,
        };
        let types = types_alone(args, is_full)?;
        let (paths, is_list) = match (args.get("path"), args.get("paths")) {
            (Some(Value::String(path)), None) => (vec![path.as_str()], false),
            (None, Some(Value::Array(paths))) => (paths.iter().map(Value::as_str).collect::<Option<_>>().ok_or(WHICH)?, true),
            _ => return Err(WHICH),
        };
        if paths.is_empty() || paths.len() > limits.batch_max.get() {
            return Err(FaceError::Count { of: "paths", max: limits.batch_max });
        }
        Ok(Self { paths, is_list, is_full, types })
    }
}

/// The types `args` ask for alone, which goes with a whole answer (`is_full`); none for the commands themselves.
fn types_alone(args: &JsonObject, is_full: bool) -> Result<Vec<&str>, FaceError> {
    const TYPES: FaceError = FaceError::Request("`types` is a list of names and goes with `full`");
    match args.get("types") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(types)) if is_full => types.iter().map(Value::as_str).collect::<Option<_>>().ok_or(TYPES),
        Some(_) => Err(TYPES),
    }
}

/// The commands `args` name, each type they share told once. A whole answer over the limit leaves out its largest types and
/// names them, and `types` asks for those.
pub(crate) async fn describe(root: &Root, cx: &CallContext, args: &JsonObject, limits: &McpSettings) -> Result<Value, FaceError> {
    let asked = Asked::of(args, limits)?;
    let mut told = Vec::with_capacity(asked.paths.len());
    let mut defs = Definitions::default();
    let mut named = short::Named::default();
    for path in &asked.paths {
        let target = catalogue::resolve(root, cx, path).await?;
        told.push(command(&target, asked.is_full, (&mut named, &mut defs))?);
    }
    if !asked.types.is_empty() {
        let out = json!({ "$schema": DIALECT, "$defs": defs.only(&asked.types)? });
        return fitting(out, limits);
    }
    let mut out = if asked.is_list {
        Map::from_iter([("commands".to_owned(), told.into_iter().map(Value::Object).collect())])
    } else {
        told.pop().unwrap_or_default()
    };
    if asked.is_full {
        out.insert("$schema".to_owned(), json!(DIALECT));
        named.write_errors(&mut out);
        let (defs, left_out) = within(defs.into_map(), size_of(&Value::Object(out.clone())), limits);
        out.insert("$defs".to_owned(), Value::Object(defs));
        if !left_out.is_empty() {
            out.insert(LEFT_OUT.to_owned(), json!(left_out));
        }
    } else {
        named.write_types(&mut out);
    }
    fitting(Value::Object(out), limits)
}

/// The names of the types a whole answer has no room for.
const LEFT_OUT: &str = "left_out";

/// Those of `defs` that fit in an answer beside what already takes `taken`, and the names of the others: the largest go first,
/// as few as will do.
fn within(mut defs: Map<String, Value>, taken: ReplySize, limits: &McpSettings) -> (Map<String, Value>, Vec<String>) {
    let mut left_out = Vec::new();
    let room = |defs: &Map<String, Value>, left_out: &[String]| {
        let all = json!({ "$defs": defs, LEFT_OUT: left_out });
        taken.get().saturating_add(size_of(&all).get()) <= limits.reply_max.get()
    };
    while !defs.is_empty() && !room(&defs, &left_out) {
        let largest = defs.iter().max_by_key(|(_, schema)| size_of(schema)).map(|(name, _)| name.clone());
        let Some(name) = largest else { break };
        defs.shift_remove(&name);
        left_out.push(name);
    }
    (defs, left_out)
}

/// `out`, where it is within the limit.
fn fitting(out: Value, limits: &McpSettings) -> Result<Value, FaceError> {
    let size = size_of(&out);
    if size > limits.reply_max {
        return Err(FaceError::TooBig { what: Oversized::Reply, size, max: limits.reply_max });
    }
    Ok(out)
}

/// What is told of the command `target`, whole or in short; the types it shares with others go to `named` and `defs`.
fn command(target: &Target, is_full: bool, (named, defs): (&mut short::Named, &mut Definitions)) -> Result<Map<String, Value>, FaceError> {
    let (mut out, parts) = parts(target)?;
    for (key, schema) in parts {
        let schema = defs.take(schema);
        if is_full {
            if let Some(error) = error_of(key, &schema) {
                out.insert("errors".to_owned(), json!(named.errors(error, defs)));
            }
            out.insert(key.to_owned(), schema);
        } else {
            shorten(&mut out, key, &schema, (&mut *named, &*defs));
        }
    }
    Ok(out)
}

/// The whole schema of each part of a command: its arguments, its result.
type Parts = Vec<(&'static str, Value)>;

/// What is told of `target` in either form, and the schemas of what it takes and gives.
fn parts(target: &Target) -> Result<(Map<String, Value>, Parts), FaceError> {
    let mut out = Map::new();
    if let Some(mark) = catalogue::mark_of(&target.path) {
        out.insert(NOT_BUILT.to_owned(), json!(mark.to_string()));
    }
    out.insert("path".to_owned(), json!(target.path));
    let Named::Item(item) = &target.named else {
        let about = "A resource array: `query` this path for its valid indices, then name an element as `name[i]`.";
        out.insert("kind".to_owned(), json!("array"));
        out.insert("effects".to_owned(), json!(["read"]));
        out.insert("description".to_owned(), json!(about));
        return Ok((out, Vec::new()));
    };
    let entry = Entry::of(target.path.clone(), item);
    let runs = match &item.kind {
        ApiItemKindOwned::Stream { is_up: true, .. } | ApiItemKindOwned::StreamFn { .. } => "follow",
        ApiItemKindOwned::Stream { .. } | ApiItemKindOwned::FlowSink { .. } => "send",
        _ if reads_only(entry.effects) => "query",
        _ => "execute",
    };
    out.insert("kind".to_owned(), json!(entry.kind));
    out.insert("effects".to_owned(), json!(entry.effects.names().collect::<Vec<_>>()));
    out.insert("tool".to_owned(), json!(runs));
    let schemas = codec(&target.model).item_schemas(item).map_err(FaceError::Schema)?;
    if let Some(description) = schemas.description {
        out.insert("description".to_owned(), json!(description));
    }
    let parts = [
        ("arguments", schemas.arguments),
        ("result", schemas.result),
        ("value", schemas.value),
        ("write_error", schemas.write_error),
    ];
    let mut all = Vec::with_capacity(parts.len());
    for (key, schema) in parts {
        if let Some(mut schema) = schema {
            json_text::describe(&target.model, &mut schema);
            all.push((key, schema));
        }
    }
    Ok((out, all))
}

/// What the part `key` of a command, whose schema is `schema`, says of its errors.
fn error_of<'s>(key: &str, schema: &'s Value) -> Option<&'s Value> {
    if key == "write_error" {
        return Some(schema);
    }
    schema.pointer("/oneOf/1/properties/Err")
}

/// Tells the part `key` of a command, whose schema is `schema`, in short: a result as what `Ok` holds. An answer with an
/// error says what it means, so the errors are left to the full form.
fn shorten(out: &mut Map<String, Value>, key: &'static str, schema: &Value, (named, defs): (&mut short::Named, &Definitions)) {
    if key == "write_error" {
        return;
    }
    let ok = error_of(key, schema).and(schema.pointer("/oneOf/0/properties/Ok"));
    let told = match ok {
        Some(ok) => format!("{{Ok: {}}}", named.shape(ok, defs)),
        None => named.shape(schema, defs),
    };
    out.insert(key.to_owned(), json!(told));
}
