//! What an attached decoder needs of the session it is attached in, and of the scripts of its project.

use std::sync::Arc;
use sw_api_types::SessionId;
use sw_describe::Describers;
use sw_script::Language;
use sw_script_api::{ScriptId, ScriptTextOwned};
use sw_session_host::{Clock, Tasks};

/// The session a decoder is attached in, as the decoder sees it.
pub trait SessionHost: sw_jobs::Host {
    /// The session's clock.
    fn clock(&self) -> &Arc<dyn Clock>;

    /// Where the decoder's work runs.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// Tells the items of every type the app knows, such as which of them are errors.
    fn describers(&self) -> &Arc<Describers>;

    /// Whether the session ended with its process.
    fn has_left(&self) -> bool;
}

/// The scripts of every open session and what runs them.
pub trait Texts: Send + Sync {
    /// The text of `script` as `session` has it now.
    fn script(&self, session: SessionId, script: ScriptId) -> Option<ScriptTextOwned>;

    /// The language scripts are written in, once the app gave one.
    fn language(&self) -> Option<Arc<dyn Language>>;
}
