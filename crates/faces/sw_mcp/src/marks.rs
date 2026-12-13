//! What the MCP face leaves in the app's own log (PLAT-15): each tool call with its path, outcome and time.

use serde_json::{Map, Value};
use sw_actors::head;
use ww_si::Nanos;

/// Longest tool name in a mark, in bytes: an agent may send any.
const TOOL_HEAD_MAX: usize = 16;

/// Longest path in a mark, in bytes: it shares a mark's 128 bytes of arguments with the other fields.
const PATH_HEAD_MAX: usize = 80;

/// The call of `tool` with `args`, begun at `began`, ended with `outcome`. Of `args` only the path is logged.
// TODO(PLAT-16): make this a span once logweaver's spans can be held across an await
pub(crate) fn tool_call(tool: &str, args: &Map<String, Value>, outcome: &'static str, began: Nanos<u64>) {
    let path = args.get("path").and_then(Value::as_str).unwrap_or_default();
    logweaver_marks::info!(
        name: "mcp.call",
        "{tool} {path}: {outcome} after {took_ns} ns",
        tool: str = head(tool, TOOL_HEAD_MAX),
        outcome: str = outcome,
        took_ns: u64 = logweaver_marks::now().get().saturating_sub(began.get()),
        path: str = head(path, PATH_HEAD_MAX)
    );
}
