//! Grants: a person's leave for an actor to do without asking what the policy would ask.

use crate::policy::{Device, device_matches};
use sw_actors_api::{ActorsError, GRANTS_MAX};
use sw_api_types::{ActorId, Effects, GrantEnd, GrantId, GrantOwned, GrantSpecOwned, LimitError, SessionTime};

struct Live {
    grant: GrantOwned,
    /// Calls left of a [GrantEnd::Calls] grant.
    calls_left: Option<u16>,
}

/// The grants in force.
#[derive(Default)]
pub(crate) struct Grants {
    live: Vec<Live>,
    last_id: u32,
    /// A grant came or went since [Grants::take_moved].
    moved: bool,
}

impl Grants {
    /// Adds a grant by person `by`; refused past [GRANTS_MAX].
    pub(crate) fn add(&mut self, spec: GrantSpecOwned, by: ActorId, now: SessionTime) -> Result<GrantId, ActorsError> {
        self.prune(now);
        if self.live.len() >= GRANTS_MAX {
            return Err(ActorsError::Limit { limit: LimitError::TooMany { max: GRANTS_MAX as u32 } });
        }
        self.last_id += 1;
        let id = GrantId(self.last_id);
        let calls_left = match spec.ends {
            GrantEnd::Calls(n) => Some(n),
            GrantEnd::SessionEnd | GrantEnd::At(_) | GrantEnd::Unknown(_) => None,
        };
        self.live.push(Live { grant: GrantOwned { id, spec, by }, calls_left });
        self.moved = true;
        Ok(id)
    }

    pub(crate) fn revoke(&mut self, id: GrantId) -> Result<(), ActorsError> {
        if self.keep(|l| l.grant.id != id) {
            Ok(())
        } else {
            Err(ActorsError::UnknownGrant)
        }
    }

    /// Ends every grant of `actor`.
    pub(crate) fn revoke_actor(&mut self, actor: ActorId) {
        self.keep(|l| l.grant.spec.actor != actor);
    }

    /// The grant that lets `actor` do `effects` on `device` now, counting the call against it.
    pub(crate) fn cover(&mut self, actor: ActorId, device: Device<'_>, effects: Effects, now: SessionTime) -> Option<GrantId> {
        self.prune(now);
        let live = self.live.iter_mut().find(|l| {
            let spec = &l.grant.spec;
            spec.actor == actor && spec.effects.contains(effects) && device_matches(&spec.device, device)
        })?;
        let id = live.grant.id;
        if let Some(left) = live.calls_left.as_mut() {
            *left = left.saturating_sub(1);
        }
        self.prune(now);
        Some(id)
    }

    /// The grant of `actor`, else of `of` on whose behalf it calls, that covers the call as [Self::cover] says.
    pub(crate) fn cover_either(
        &mut self,
        (actor, of): (ActorId, ActorId),
        device: Device<'_>,
        effects: Effects,
        now: SessionTime,
    ) -> Option<GrantId> {
        self.cover(actor, device, effects, now).or_else(|| self.cover(of, device, effects, now))
    }

    pub(crate) fn list(&mut self, now: SessionTime) -> Vec<GrantOwned> {
        self.prune(now);
        self.live.iter().map(|l| l.grant.clone()).collect()
    }

    /// Drops the grants whose time passed or whose calls are used up; an end this build does not know has passed.
    fn prune(&mut self, now: SessionTime) {
        self.keep(|l| {
            let in_time = match l.grant.spec.ends {
                GrantEnd::At(end) => now < end,
                GrantEnd::SessionEnd | GrantEnd::Calls(_) => true,
                GrantEnd::Unknown(_) => false,
            };
            in_time && l.calls_left != Some(0)
        });
    }

    /// Keeps the grants that `stays` is true for; whether one went.
    fn keep(&mut self, stays: impl FnMut(&Live) -> bool) -> bool {
        let before = self.live.len();
        self.live.retain(stays);
        let went = self.live.len() != before;
        self.moved |= went;
        went
    }

    /// Whether a grant came or went since the last call.
    pub(crate) fn take_moved(&mut self) -> bool {
        std::mem::take(&mut self.moved)
    }
}

#[cfg(test)]
mod tests {
    use super::Grants;
    use crate::policy::Device;
    use crate::tests::{agent, at, person, role};
    use sw_actors_api::ActorsError;
    use sw_api_types::{DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned};

    fn spec(ends: GrantEnd) -> GrantSpecOwned {
        GrantSpecOwned {
            actor: agent().id,
            device: DeviceMatchOwned::Role(role("pw0")),
            effects: Effects::ACTUATE,
            ends,
        }
    }

    #[test]
    fn a_grant_covers_its_actor_device_and_effects_only() {
        let mut grants = Grants::default();
        let id = grants.add(spec(GrantEnd::SessionEnd), person().id, at(0)).expect("added");
        let pw1 = Device::Role("pw0");
        assert_eq!(grants.cover(agent().id, pw1, Effects::ACTUATE, at(1)), Some(id));
        assert_eq!(grants.cover(agent().id, Device::Role("pw1"), Effects::ACTUATE, at(1)), None);
        assert_eq!(
            grants.cover(agent().id, pw1, Effects::ACTUATE.union(Effects::RESET), at(1)),
            None,
            "every bit asked"
        );
        assert_eq!(grants.cover(person().id, pw1, Effects::ACTUATE, at(1)), None, "another actor");
    }

    #[test]
    fn a_grant_ends_after_its_calls_or_at_its_time() {
        let mut grants = Grants::default();
        grants.add(spec(GrantEnd::Calls(2)), person().id, at(0)).expect("added");
        let pw1 = Device::Role("pw0");
        assert!(grants.cover(agent().id, pw1, Effects::ACTUATE, at(1)).is_some());
        assert!(grants.cover(agent().id, pw1, Effects::ACTUATE, at(2)).is_some());
        assert!(grants.cover(agent().id, pw1, Effects::ACTUATE, at(3)).is_none(), "two calls used");
        assert!(grants.list(at(3)).is_empty());

        grants.add(spec(GrantEnd::At(at(10))), person().id, at(0)).expect("added");
        assert!(grants.cover(agent().id, pw1, Effects::ACTUATE, at(9)).is_some());
        assert!(grants.cover(agent().id, pw1, Effects::ACTUATE, at(10)).is_none(), "its end is past");
    }

    #[test]
    fn revoking_ends_a_grant() {
        let mut grants = Grants::default();
        let id = grants.add(spec(GrantEnd::SessionEnd), person().id, at(0)).expect("added");
        grants.revoke(id).expect("revoked");
        assert_eq!(grants.revoke(id), Err(ActorsError::UnknownGrant));
        grants.add(spec(GrantEnd::SessionEnd), person().id, at(0)).expect("added");
        grants.revoke_actor(agent().id);
        assert!(grants.list(at(0)).is_empty());
    }
}
