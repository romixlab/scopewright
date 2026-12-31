//! The MCP face of Scopewright (AI-2): an agent lists, describes and calls the command API over the Model Context
//! Protocol, and every call goes through the gate as the agent's own actor.
//!
//! [McpFace] serves one MCP session per byte stream the host hands it. A session joins the actors as an agent named
//! from the client's `clientInfo`, on a connection of its own, and leaves when the stream ends. Its tools:
//!
//! - `guide`: what the app can do for a job or in an area, and worked calls by topic, from [sw_guide]; the start text is the server's instructions.
//! - `list`: the commands by dotted path (`capture.items`, `devices.pw0.plug.vbus_cycle`), with their effects.
//! - `describe`: one command, with the JSON Schema of its arguments and result.
//! - `query`: a read command; the tool carries `readOnlyHint`.
//! - `execute`: any command; the tool carries `destructiveHint`.
//! - `batch`: calls in order, stopping at the first error.
//! - `follow`: a stream's items for a while; a counted or reliable one answers a cursor to go on from later.
//! - `send`: items written into a sink; the tool carries `destructiveHint`.
//!
//! A call names the open project it is for with `project`, else it is for the agent's default.
//!
//! The JSON and the schemas come from the API's model and each mounted device's through `ww_json`, and a call is a
//! request by path: nothing is written per command. A call the policy holds for a person's approval stays open, with
//! progress notifications naming the approval, until the person answers, it expires or the client gives up.

mod activity;
mod calls;
mod catalogue;
mod definitions;
mod describe;
mod guide;
mod json_text;
mod marks;
mod path;
mod pictures;
mod projects;
mod refs;
mod server;
mod short;
mod streams;

pub use server::{McpFace, OPEN_WAIT_MAX, PROGRESS_EVERY, ServeError};
pub use streams::{FOLLOW_ITEMS_MAX, FOLLOW_WAIT_MAX};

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
    /// The guide has no such topic or area; the text lists those it has.
    Guide(sw_guide::Unknown),
    /// The path names no command, or not one called this way.
    Lookup(LookupError),
    /// `query` or `follow` was given a command that does more than read; `instead` says what to do.
    NotRead {
        path: String,
        effects: String,
        instead: &'static str,
    },
    /// The list `of`, a batch's `calls` or a send's `items`, is empty or holds more than
    /// [sw_settings::McpSettings::batch_max].
    Count { of: &'static str, max: NonZeroUsize },
    /// `what` is over [sw_settings::McpSettings::reply_max].
    TooBig { what: Oversized, size: ReplySize, max: ReplySize },
    /// The JSON does not fit the command's types, or its answer does not turn into JSON.
    Json(ww_json::JsonError),
    /// The JSON Schema of a command could not be written.
    Schema(ww_json::schema::SchemaError),
    /// The call failed: refused by the gate, held past its approval, or failed where it ran.
    Call(wire_weaver::call::Error),
    /// A model could not be read or a value not encoded with it.
    Model(Box<dyn core::error::Error + Send + Sync>),
}

/// What no reply has room for.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Oversized {
    /// The whole reply: a smaller question fits.
    Reply,
    /// The next item of a stream alone.
    Item,
}

impl Oversized {
    fn told(self, size: ReplySize, max: ReplySize, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (size, max) = (size.get(), max.get());
        match self {
            Self::Reply => write!(f, "the reply is {size} bytes of JSON, over {max}: ask for less (a range, a limit)"),
            Self::Item => write!(f, "one item is {size} bytes of JSON and a reply holds {max} (the setting `mcp.reply_max`)"),
        }
    }
}

impl FaceError {
    fn model(what: &'static str) -> Self {
        Self::Model(what.into())
    }

    /// Whether it looks like a fault of the app itself, not of the call: an answer that broke its own contract.
    pub(crate) fn is_fault(&self) -> bool {
        match self {
            Self::Call(error) => matches!(error.kind(), wire_weaver::call::ErrorKind::Internal),
            Self::Schema(_) | Self::Model(_) => true,
            _ => false,
        }
    }

    /// Whether its text may hold what a device, a file or a script wrote. The others are the face's own words, which
    /// tell the agent what to do instead.
    pub(crate) fn is_data(&self) -> bool {
        match self {
            Self::Json(_) | Self::Schema(_) | Self::Call(_) | Self::Model(_) => true,
            Self::Request(_) | Self::Guide(_) | Self::Lookup(_) | Self::NotRead { .. } | Self::Count { .. } | Self::TooBig { .. } => false,
        }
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
            Self::Guide(unknown) => unknown.fmt(f),
            Self::Lookup(error) => error.fmt(f),
            Self::NotRead { path, effects, instead } => write!(f, "`{path}` does more than read ({effects}): {instead}"),
            Self::Count { of, max } => write!(f, "bad request: `{of}` holds 1 to {max} {of}"),
            Self::TooBig { what, size, max } => what.told(*size, *max, f),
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
