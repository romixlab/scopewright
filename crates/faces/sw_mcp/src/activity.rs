//! What a session's agent does, as the people in its project see it (AI-25): in the presence, and in the title of its tile.

use rmcp::model::JsonObject;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use sw_actors::{Connection, clipped};
use sw_agent::{Calling, Seat};
use sw_api::sw_view_api::{ACTIVITY_MAX, ActivityOwned};
use sw_api_types::ActorId;
use sw_commands::Commands;
use wire_weaver::ConnectionId;
use wire_weaver::prelude::MaxLen;

/// The calls of one session that run or wait now.
#[derive(Default)]
pub(crate) struct Running {
    calls: Mutex<Calls>,
}

#[derive(Default)]
struct Calls {
    /// The calls begun so far, which number each.
    begun: u64,
    /// What each open call does; the newest is shown.
    open: BTreeMap<u64, ActivityOwned>,
}

/// Who calls.
pub(crate) struct Caller<'s> {
    pub commands: &'s Commands,
    pub connection: Connection,
    pub actor: ActorId,
    /// The tile the client runs in.
    pub seat: Option<&'s Seat>,
}

/// A call on its way; dropped once it ended, also when its client cancelled it.
pub(crate) struct Call<'s> {
    running: &'s Running,
    caller: Caller<'s>,
    number: u64,
    _tile: Option<Calling>,
}

impl Running {
    fn locked(&self) -> MutexGuard<'_, Calls> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Shows that `caller` calls the tool `name` with `args`, until what this returns is dropped.
    pub(crate) fn begin<'s>(&'s self, caller: Caller<'s>, name: &str, args: &JsonObject) -> Call<'s> {
        let mut calls = self.locked();
        calls.begun += 1;
        let number = calls.begun;
        calls.open.insert(number, activity(name, args));
        drop(calls);
        let tile = caller.seat.map(|seat| caller.commands.agents().call(seat.tile));
        let call = Call { running: self, caller, number, _tile: tile };
        call.show();
        call
    }
}

impl Call<'_> {
    /// Shows what the session does now.
    fn show(&self) {
        let calls = self.running.locked();
        let now = calls.open.last_key_value().map_or(ActivityOwned::Idle, |(_, activity)| activity.clone());
        let commands = self.caller.commands.on(ConnectionId(self.caller.connection.0));
        // Under the lock: of two calls at once, the later word stays. A full presence leaves the agent out of it.
        let _shown = commands.set_activity(self.caller.actor, now);
    }
}

impl Drop for Call<'_> {
    fn drop(&mut self) {
        self.running.locked().open.remove(&self.number);
        self.show();
    }
}

/// What a call of the tool `name` with `args` does.
fn activity(name: &str, args: &JsonObject) -> ActivityOwned {
    let what = match name {
        "execute" | "send" => args.get("path").and_then(Value::as_str).unwrap_or(name),
        "batch" => name,
        _ => return ActivityOwned::Reading,
    };
    MaxLen::new(clipped(what, ACTIVITY_MAX)).map_or(ActivityOwned::Reading, ActivityOwned::Running)
}
