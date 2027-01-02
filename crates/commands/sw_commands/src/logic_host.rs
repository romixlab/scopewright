//! What the commands on logic analyzers need of the process and its sessions (LA-1).

use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_calls::Who;
use sw_logic_commands::{InUse, LogicHost, LogicSession};
use sw_session::{Editor, ItemError, Tapes};
use sw_session_api::{SessionError, SpillWhy};
use sw_sound_commands::Room;
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_si::Bytes;

impl LogicSession for Session {
    fn who(&self, cx: &CallContext) -> Result<Who, Error> {
        Self::who(self, cx)
    }

    fn edit_as<T>(&self, who: &Who, edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>) -> Result<T, ItemError> {
        Self::edit_as(self, who, edit)
    }

    fn make_room(self: &Arc<Self>, bytes: Bytes<u64>) -> BoxFuture<'_, Result<(), CallError<SessionError>>> {
        Box::pin(async move {
            match crate::memory::room_for(self, bytes) {
                Room::Fits => Ok(()),
                Room::Spill => crate::memory::spill(self, SpillWhy::Opened).await.map(drop),
                Room::Full(memory_max) => Err(CallError::Api(SessionError::NoRoom { bytes, memory_max })),
            }
        })
    }

    fn free(&self) -> Option<Bytes<u64>> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::disk_left::free(self);
        #[cfg(target_arch = "wasm32")]
        None
    }
}

impl LogicHost for Process {
    fn analyzers_in_use(&self) -> &InUse {
        &self.analyzers
    }
}
