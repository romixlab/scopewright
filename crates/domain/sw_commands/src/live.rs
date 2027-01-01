//! The live values of a session's open panels (REC-25).

use crate::commands::Commands;
use crate::state::Session;
use std::sync::Arc;
use sw_capture::Tick;
use sw_live::{Live, LiveError};
use sw_session_host::lock::locked;
use ww_si::Count;

impl Commands {
    /// The live values of the project the window shows, a store made with the first panel that asks. Its size is the setting
    /// `live.memory` then; a project opened in the session's place starts another.
    ///
    /// # Errors
    ///
    /// [LiveError::Store] when the store cannot be made.
    pub fn live(&self) -> Result<Live, LiveError> {
        self.shown().live()
    }
}

impl Session {
    fn live(&self) -> Result<Live, LiveError> {
        let clock = self.tapes().captures().session();
        let memory = locked(&self.settings).settings_of(self.id).live.memory;
        let mut live = locked(&self.live);
        if let Some(live) = live.as_ref().filter(|live| live.captures().session() == clock) {
            return Ok(live.clone());
        }
        let host = Arc::clone(&self.clock);
        let made = Live::new(Count::new(memory.get()), clock)?.timed(Arc::new(move || Tick(host.now().raw())));
        *live = Some(made.clone());
        Ok(made)
    }
}
