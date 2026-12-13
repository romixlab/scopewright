//! The settings of the MCP face and its socket.

use core::num::NonZeroUsize;
use ww_si::Count;
use ww_si::units::Byte;

/// The size of a reply's JSON text.
pub type ReplySize = Count<Byte, u64>;

/// How agents reach the app over MCP, and how much one tool call may ask for.
///
/// Large data comes as ranges, pages and summaries, not as a bigger reply: an agent's client cuts what is over its
/// own limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpSettings {
    /// Whether the app listens for agents on its local socket, which only its own user can open. On by default.
    pub socket: bool,
    /// Most commands in one page of `list`. 1000 by default.
    pub list_page_max: NonZeroUsize,
    /// Most calls in one `batch`. 256 by default.
    pub batch_max: NonZeroUsize,
    /// Most JSON in one reply: a bigger answer is refused, never cut, and a page of `list` ends before it.
    /// 64 KiB by default, about 16k tokens; Claude Code cuts an MCP tool's output at 25,000 tokens by default.
    pub reply_max: ReplySize,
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
        }
    }
}
