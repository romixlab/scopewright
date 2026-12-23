//! Where a call goes: the device each role has, and the session each connection is on. What a person allowed for one
//! device or one session never passes to another.

use crate::registry::Connection;
use crate::{Actors, State};
use std::collections::BTreeMap;
use sw_api_types::SessionId;
use ww_si::Seq;
use ww_si::units::Event;

/// A role and the hub's key of its device; `None` while it has none.
pub type Bound = (String, Option<String>);

/// The device each role has, or had last while it is unplugged.
#[derive(Default)]
pub(crate) struct Places {
    keys: BTreeMap<String, String>,
    /// The revision of the roles read last.
    revision: Seq<Event, u64>,
}

impl Places {
    /// The key of the device `role` has or had last.
    pub(crate) fn key_of(&self, role: &str) -> Option<&str> {
        self.keys.get(role).map(String::as_str)
    }
}

impl Actors {
    /// Notes the roles of the hub's devices as they are at `revision`; an older reading changes nothing.
    ///
    /// A role that has another device than before, or is gone, ends its grants and withdraws the calls that wait for
    /// it. One whose device is unplugged keeps them: they hold again when the same device is back.
    pub fn roles_are(&self, roles: &[Bound], revision: Seq<Event, u64>) {
        self.change(|state| {
            if revision.is_before(state.places.revision) {
                return;
            }
            state.places.revision = revision;
            let gone: Vec<String> = state
                .places
                .keys
                .keys()
                .filter(|known| !roles.iter().any(|(role, _)| role == *known))
                .cloned()
                .collect();
            for role in gone {
                state.places.keys.remove(&role);
                end_role(state, &role, None);
            }
            for (role, key) in roles {
                let Some(key) = key else { continue };
                if state.places.key_of(role) != Some(key) {
                    state.places.keys.insert(role.clone(), key.clone());
                    end_role(state, role, Some(key));
                    state.policy_moved |= state.rules.device_moved(role, key);
                }
            }
        });
    }

    /// The hub's key of the device `role` has, or had last while it is unplugged.
    pub fn device_of(&self, role: &str) -> Option<String> {
        self.lock().places.key_of(role).map(str::to_owned)
    }

    /// Withdraws each waiting call whose caller is, by `now`, on another session than the one it asked for.
    pub fn sessions_are(&self, now: &BTreeMap<Connection, SessionId>) {
        self.change(|state| state.approvals.end_moved(now));
    }
}

/// Ends what was allowed on `role` for another device than the one of `key`, for any with `None`.
fn end_role(state: &mut State, role: &str, key: Option<&str>) {
    state.grants.end_role(role, key);
    state.approvals.end_role(role, key);
    state.scripts.role_moved(role);
}
