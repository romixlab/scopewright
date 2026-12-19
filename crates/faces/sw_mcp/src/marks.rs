//! What the MCP face leaves in the app's own log (PLAT-15): each tool call with its path and outcome.

use logweaver_marks::{ArgKind, AsyncSpan, Callsite, Field, kind};
use serde_json::{Map, Value};
use sw_actors::head;

/// Longest tool name in a mark, in bytes: an agent may send any.
const TOOL_HEAD_MAX: usize = 16;

/// Longest path in a mark, in bytes: it shares a mark's 128 bytes of arguments with the other fields.
const PATH_HEAD_MAX: usize = 80;

/// A tool call, from the request to its outcome. A guard dropped before an end (the client cancelled the call) is
/// recorded as dropped (PLAT-16).
static MCP_CALL: Callsite = Callsite::span("mcp.call")
    .with_fields(&[
        Field::new("tool", ArgKind::Str),
        Field::new("path", ArgKind::Str),
        Field::new("outcome", ArgKind::Str),
    ])
    .at(module_path!(), file!(), line!());

/// Opens the span of a call of `tool` with `args`. Of `args` only the path is kept.
pub(crate) fn tool_call(tool: &str, args: &Map<String, Value>) -> AsyncSpan {
    let tool = head(tool, TOOL_HEAD_MAX);
    let path = args.get("path").and_then(Value::as_str).unwrap_or_default();
    let path = head(path, PATH_HEAD_MAX);
    logweaver_marks::async_span_with(&MCP_CALL, |call| {
        call.str(0, tool);
        call.str(1, path);
    })
}

/// Ends `call` with `outcome`.
pub(crate) fn tool_call_ended(mut call: AsyncSpan, outcome: &'static str) {
    call.field::<kind::Str, _>("outcome", outcome);
    call.end();
}
