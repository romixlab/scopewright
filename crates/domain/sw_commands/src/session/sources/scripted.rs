//! The decoder of an attachment that is written as a script (DEC-6): its text, read from the session's scripts and
//! compiled again when it changed.

use crate::decoders::{Unready, of_text};
use crate::process::Process;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::SessionId;
use sw_decode::{DecoderKind, Halt, script_of};
use sw_script_api::{ScriptId, ScriptRevision};
use sw_session_host::lock::locked;

/// The script a decoder is written as.
pub(super) struct Script {
    process: Weak<Process>,
    session: SessionId,
    script: ScriptId,
    /// The text last loaded.
    loaded: Mutex<Option<ScriptRevision>>,
}

impl Script {
    /// The script the decoder `id` of `session` is written as; `None` for a decoder of another kind.
    pub(super) fn of(process: &Arc<Process>, session: SessionId, id: &str) -> Option<Self> {
        let script = ScriptId(script_of(id)?);
        Some(Self {
            process: Arc::downgrade(process),
            session,
            script,
            loaded: Mutex::new(None),
        })
    }

    /// The script's id.
    pub(super) fn id(&self) -> ScriptId {
        self.script
    }

    /// The decoder of its text now, which runs until `halt` is asked. Compiles: not for a thread that serves calls.
    pub(super) fn load(&self, halt: &Halt) -> Result<DecoderKind, Unready> {
        let process = self.process.upgrade().ok_or(Unready::Gone)?;
        let text = process.scripts.script(self.session, self.script).ok_or(Unready::Gone)?;
        *locked(&self.loaded) = Some(text.info.revision);
        of_text(&process, &text, halt)
    }

    /// Whether the text last loaded is still the script's.
    pub(super) fn is_current(&self) -> bool {
        let text = self.process.upgrade().and_then(|process| process.scripts.script(self.session, self.script));
        text.map(|text| text.info.revision) == *locked(&self.loaded)
    }

    /// The process, while it runs.
    pub(super) fn process(&self) -> Option<Arc<Process>> {
        self.process.upgrade()
    }
}
