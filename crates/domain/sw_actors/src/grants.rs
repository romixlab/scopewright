//! Grants: a person's leave for an actor to do without asking what the policy would ask.

use crate::fit;
use crate::policy::{Device, covers, role_of};
use crate::project::{Named, ProjectKey};
use crate::ruling::shown_name;
use sw_actors_api::{ActorsError, GRANTS_MAX};
use sw_api_types::{ActorId, DeviceKeyOwned, Effects, GrantEnd, GrantId, GrantOwned, GrantSpecOwned, LimitError, SessionTime};

struct Live {
    grant: GrantOwned,
    /// The project it counts in.
    project: ProjectKey,
    /// The hub's key of the device the role it names had when it was granted.
    key: Option<String>,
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
    /// The next number of a grant, of a kept one too: an act names its grant by it.
    pub(crate) fn next_id(&mut self) -> GrantId {
        self.last_id += 1;
        GrantId(self.last_id)
    }

    /// Notes that the kept grants moved, which are told with these.
    pub(crate) fn touch(&mut self) {
        self.moved = true;
    }

    /// Adds a grant by person `by`, for the device of `key` when it names a role, that counts in `project` alone; refused past [GRANTS_MAX].
    pub(crate) fn add(
        &mut self,
        (spec, key): (GrantSpecOwned, Option<String>),
        project: Named<'_>,
        by: ActorId,
        now: SessionTime,
    ) -> Result<GrantId, ActorsError> {
        self.prune(now);
        if self.live.len() >= GRANTS_MAX {
            return Err(ActorsError::Limit { limit: LimitError::TooMany { max: GRANTS_MAX as u32 } });
        }
        let id = self.next_id();
        let calls_left = match spec.ends {
            GrantEnd::Calls(n) => Some(n),
            GrantEnd::SessionEnd | GrantEnd::At(_) | GrantEnd::Unknown(_) => None,
        };
        let key = key.filter(|_| role_of(&spec.device).is_some());
        let device = key.as_deref().and_then(fit).map(DeviceKeyOwned);
        let grant = GrantOwned {
            id,
            spec,
            by,
            device,
            session: project.key.session,
            project: shown_name(project.name),
        };
        self.live.push(Live { grant, project: project.key, key, calls_left });
        self.moved = true;
        Ok(id)
    }

    pub(crate) fn revoke(&mut self, id: GrantId, is_seen: impl Fn(ActorId) -> bool) -> Result<(), ActorsError> {
        if self.keep(|l| l.grant.id != id || !is_seen(l.grant.spec.actor)) {
            Ok(())
        } else {
            Err(ActorsError::UnknownGrant)
        }
    }

    /// Ends every grant of `actor`.
    pub(crate) fn revoke_actor(&mut self, actor: ActorId) {
        self.keep(|l| l.grant.spec.actor != actor);
    }

    /// Ends every grant that names `role` for another device than the one of `key`; for any device with `None`.
    pub(crate) fn end_role(&mut self, role: &str, key: Option<&str>) {
        self.keep(|l| role_of(&l.grant.spec.device) != Some(role) || (key.is_some() && l.key.as_deref() == key));
    }

    /// Ends every grant that counts in `project`.
    pub(crate) fn end_project(&mut self, project: ProjectKey) {
        self.keep(|l| l.project != project);
    }

    /// The grant that lets `actor` do `effects` in `project` on `device` now, counting the call against it.
    pub(crate) fn cover(
        &mut self,
        actor: ActorId,
        (project, device): (ProjectKey, Device<'_>),
        effects: Effects,
        now: SessionTime,
    ) -> Option<GrantId> {
        self.prune(now);
        let live = self.live.iter_mut().find(|l| {
            let spec = &l.grant.spec;
            l.project == project && spec.actor == actor && spec.effects.contains(effects) && covers(&spec.device, l.key.as_deref(), device)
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
        on: (ProjectKey, Device<'_>),
        effects: Effects,
        now: SessionTime,
    ) -> Option<GrantId> {
        self.cover(actor, on, effects, now).or_else(|| self.cover(of, on, effects, now))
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
    use crate::project::{Nth, ProjectKey};
    use crate::tests::{BENCH, agent, at, device, person, role};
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

    /// A grant for pw0 while it has the device "usb:a".
    fn on_a(ends: GrantEnd) -> (GrantSpecOwned, Option<String>) {
        (spec(ends), Some("usb:a".to_owned()))
    }

    #[test]
    fn a_grant_for_a_role_stays_with_its_device() {
        let mut grants = Grants::default();
        let id = grants.add(on_a(GrantEnd::SessionEnd), BENCH, person().id, at(0)).expect("added");
        let key = grants.list(at(0)).first().and_then(|grant| grant.device.clone());
        assert_eq!(key.map(|key| key.0.as_str().to_owned()).as_deref(), Some("usb:a"), "the grant names its device");
        let mut on = |key| grants.cover(agent().id, (BENCH.key, device("pw0", key)), Effects::ACTUATE, at(1));
        assert_eq!(on(Some("usb:b")), None, "another device under the role");
        assert_eq!(on(None), None, "one not from the hub");
        assert_eq!(on(Some("usb:a")), Some(id));
        grants.end_role("pw0", Some("usb:a"));
        assert_eq!(grants.list(at(1)).len(), 1, "the same device came back");
        grants.end_role("pw0", Some("usb:b"));
        assert!(grants.list(at(1)).is_empty());
    }

    #[test]
    fn a_grant_covers_its_actor_device_and_effects_only() {
        let mut grants = Grants::default();
        let id = grants.add(on_a(GrantEnd::SessionEnd), BENCH, person().id, at(0)).expect("added");
        let pw0 = (BENCH.key, device("pw0", Some("usb:a")));
        assert_eq!(grants.cover(agent().id, pw0, Effects::ACTUATE, at(1)), Some(id));
        assert_eq!(grants.cover(agent().id, (BENCH.key, device("pw1", Some("usb:a"))), Effects::ACTUATE, at(1)), None);
        assert_eq!(
            grants.cover(agent().id, pw0, Effects::ACTUATE.union(Effects::RESET), at(1)),
            None,
            "every bit asked"
        );
        assert_eq!(grants.cover(person().id, pw0, Effects::ACTUATE, at(1)), None, "another actor");
    }

    #[test]
    fn a_grant_counts_in_its_project_only() {
        let mut grants = Grants::default();
        let id = grants.add(on_a(GrantEnd::SessionEnd), BENCH, person().id, at(0)).expect("added");
        let named = grants.list(at(0)).first().map(|grant| (grant.session, grant.project.as_str().to_owned()));
        assert_eq!(named, Some((BENCH.key.session, BENCH.name.to_owned())), "the grant names its project");
        let next = ProjectKey { nth: Nth(1), ..BENCH.key };
        let pw0 = device("pw0", Some("usb:a"));
        assert_eq!(grants.cover(agent().id, (next, pw0), Effects::ACTUATE, at(1)), None, "the next one of its session");
        grants.end_project(next);
        assert_eq!(grants.cover(agent().id, (BENCH.key, pw0), Effects::ACTUATE, at(1)), Some(id));
        grants.end_project(BENCH.key);
        assert!(grants.list(at(1)).is_empty());
    }

    #[test]
    fn a_grant_ends_after_its_calls_or_at_its_time() {
        let mut grants = Grants::default();
        grants.add(on_a(GrantEnd::Calls(2)), BENCH, person().id, at(0)).expect("added");
        let pw0 = (BENCH.key, device("pw0", Some("usb:a")));
        assert!(grants.cover(agent().id, pw0, Effects::ACTUATE, at(1)).is_some());
        assert!(grants.cover(agent().id, pw0, Effects::ACTUATE, at(2)).is_some());
        assert!(grants.cover(agent().id, pw0, Effects::ACTUATE, at(3)).is_none(), "two calls used");
        assert!(grants.list(at(3)).is_empty());

        grants.add(on_a(GrantEnd::At(at(10))), BENCH, person().id, at(0)).expect("added");
        assert!(grants.cover(agent().id, pw0, Effects::ACTUATE, at(9)).is_some());
        assert!(grants.cover(agent().id, pw0, Effects::ACTUATE, at(10)).is_none(), "its end is past");
    }

    #[test]
    fn revoking_ends_a_grant() {
        let mut grants = Grants::default();
        let id = grants.add(on_a(GrantEnd::SessionEnd), BENCH, person().id, at(0)).expect("added");
        grants.revoke(id, |_| true).expect("revoked");
        assert_eq!(grants.revoke(id, |_| true), Err(ActorsError::UnknownGrant));
        grants.add(on_a(GrantEnd::SessionEnd), BENCH, person().id, at(0)).expect("added");
        grants.revoke_actor(agent().id);
        assert!(grants.list(at(0)).is_empty());
    }
}
