//! The MCP face of Scopewright (AI-2): an agent lists, describes and calls the command API over the Model Context
//! Protocol, and every call goes through the gate as the agent's own actor.
//!
//! [McpFace] serves one MCP session per byte stream the host hands it. A session joins the actors as an agent named
//! from the client's `clientInfo`, on a connection of its own, and leaves when the stream ends. Its tools:
//!
//! - `list`: the commands by dotted path (`capture.items`, `devices.pw0.plug.vbus_cycle`), with their effects.
//! - `describe`: one command, with the JSON Schema of its arguments and result.
//! - `query`: a read command; the tool carries `readOnlyHint`.
//! - `execute`: any command; the tool carries `destructiveHint`.
//! - `batch`: calls in order, stopping at the first error.
//!
//! The JSON and the schemas come from the API's model and each mounted device's through `ww_json`, and a call is a
//! request by path: nothing is written per command. A call the policy holds for a person's approval stays open, with
//! progress notifications naming the approval, until the person answers, it expires or the client gives up.

mod calls;
mod catalogue;
mod marks;
mod path;
mod server;

pub use server::{McpFace, OPEN_WAIT_MAX, PROGRESS_EVERY, ServeError};

use catalogue::LookupError;
use core::num::NonZeroUsize;
use sw_api::ScopewrightByPath;
use sw_commands::Served;
use sw_settings::ReplySize;

/// The command API as the face reaches it: by path, behind the gate.
type Root = ScopewrightByPath<Served>;

/// Why a tool call failed: the text the agent reads.
#[derive(Debug)]
pub(crate) enum FaceError {
    /// The tool's arguments are not what it takes.
    Request(&'static str),
    /// The path names no command, or not one called this way.
    Lookup(LookupError),
    /// `query` was given a command that does more than read.
    NotRead { path: String, effects: String },
    /// A batch is empty or holds more calls than [sw_settings::McpSettings::batch_max].
    Batch { max: NonZeroUsize },
    /// The reply is over [sw_settings::McpSettings::reply_max].
    TooBig { size: ReplySize, max: ReplySize },
    /// The JSON does not fit the command's types, or its answer does not turn into JSON.
    Json(ww_json::JsonError),
    /// The JSON Schema of a command could not be written.
    Schema(ww_json::schema::SchemaError),
    /// The call failed: refused by the gate, held past its approval, or failed where it ran.
    Call(wire_weaver::call::Error),
    /// A model could not be read or a value not encoded with it.
    Model(Box<dyn core::error::Error + Send + Sync>),
}

impl FaceError {
    fn model(what: &'static str) -> Self {
        Self::Model(what.into())
    }
}

impl From<LookupError> for FaceError {
    fn from(error: LookupError) -> Self {
        Self::Lookup(error)
    }
}

impl core::fmt::Display for FaceError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Request(what) => write!(f, "bad request: {what}"),
            Self::Lookup(error) => error.fmt(f),
            Self::NotRead { path, effects } => write!(f, "`{path}` does more than read ({effects}): call it with `execute`"),
            Self::Batch { max } => write!(f, "bad request: `calls` holds 1 to {max} calls"),
            Self::TooBig { size, max } => {
                write!(f, "the reply is {} bytes of JSON, over {}: ask for less (a range, a limit)", size.get(), max.get())
            }
            Self::Json(error) => error.fmt(f),
            Self::Schema(error) => write!(f, "schema: {error}"),
            Self::Call(error) => write!(f, "{:?}: {error}", error.kind()),
            Self::Model(error) => write!(f, "model: {error}"),
        }
    }
}

impl core::error::Error for FaceError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Lookup(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Schema(error) => Some(error),
            Self::Call(error) => Some(error),
            Self::Model(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}
