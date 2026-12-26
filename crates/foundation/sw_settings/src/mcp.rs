//! The settings of the MCP face and its socket.

use core::num::NonZeroUsize;
use exact_units::Count;
use exact_units::units::Byte;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The size of a reply's JSON text.
pub type ReplySize = Count<Byte, u64>;

/// How agents reach the app over MCP, and how much one tool call may ask for.
///
/// Large data comes as ranges, pages and summaries, not as a bigger reply: an agent's client cuts what is over its
/// own limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct McpSettings {
    /// Whether the app listens for agents and programs on its local sockets, which only its own user can open.
    pub socket: bool,
    /// Most commands in one page of `list`.
    pub list_page_max: NonZeroUsize,
    /// Most calls in one `batch`.
    pub batch_max: NonZeroUsize,
    /// Most JSON in one reply, in bytes: a bigger answer is refused, never cut, and a page of `list` ends before it.
    /// The default, 64 KiB, is about 16k tokens; Claude Code cuts an MCP tool's output at 25,000 tokens by default.
    #[schemars(with = "u64")]
    pub reply_max: ReplySize,
    /// Whether a new conversation of Claude or Codex in an agent tile starts with a short prompt: the agent reads which
    /// project is open and greets you in one line. It takes one turn of the model. A resumed conversation gets none.
    pub greet: bool,
    /// The first TCP port agents of your tiles on other PCs connect to; each further window takes the next one, up to
    /// seven more. The app listens only while such an agent runs, and on this PC's tailnet address alone. A firewall of
    /// this PC and the tailnet's rules must let the other PC in.
    pub remote_port: u16,
}

impl Default for McpSettings {
    fn default() -> Self {
        const LIST_PAGE_MAX: NonZeroUsize = NonZeroUsize::new(1000).expect("not zero");
        const BATCH_MAX: NonZeroUsize = NonZeroUsize::new(256).expect("not zero");
        const READ_REPLY_MAX: ReplySize = ReplySize::new(64 * 1024);
        Self {
            socket: true,
            list_page_max: LIST_PAGE_MAX,
            batch_max: BATCH_MAX,
            reply_max: READ_REPLY_MAX,
            greet: true,
            remote_port: 47_290,
        }
    }
}
