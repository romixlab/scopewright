//! A policy's decision for one call: the first matching rule per effect, the strictest over the call's effects.

use sw_api_types::{ActorInfoOwned, ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, PolicyOwned, RuleOwned};
use ww_api::prelude::MaxLen;

/// What a call reaches: the app itself, or the device mounted under a role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device<'a> {
    /// A command of the app that reaches no device.
    App,
    /// The device mounted under this role.
    Role(&'a str),
}

/// The effects a call counts as: an empty set, or one with bits this build does not know, counts as destructive.
///
/// An item without a declared effect may do anything, so the gate treats it as the worst case it knows.
pub fn counted(effects: Effects) -> Effects {
    if effects.is_empty() || !effects.unknown().is_empty() {
        effects.union(Effects::DESTRUCTIVE)
    } else {
        effects
    }
}

/// The effects a call of `kind` counts as. A person's call that declares none runs as it is: older firmware
/// declares few, and the view shows the item as undeclared (DEV-27). Everything else is [counted].
pub fn counted_for(kind: ActorKind, effects: Effects) -> Effects {
    if kind == ActorKind::Person && effects.is_empty() {
        effects
    } else {
        counted(effects)
    }
}

/// The effects a person is asked about before a call runs, by [default_policy]: those that lose data or cannot be
/// undone. Only a caller that shows the question where the call was made holds the call (DEV-27).
pub const PERSON_ASKED: Effects = Effects::DESTRUCTIVE.union(Effects::PERMANENT).union(Effects::RESET).union(Effects::PERSIST);

/// The built-in policy: a person is asked for destructive, permanent, reset and persist ([PERSON_ASKED]) and may
/// do the rest; an agent or a tool may read, edit and run jobs, is asked for persist, actuate, reset, destructive
/// and outbound, and is refused permanent.
pub fn default_policy() -> PolicyOwned {
    let all = Effects::NAMED.iter().fold(Effects::NONE, |acc, (bit, _)| acc.union(*bit));
    let free = Effects::READ.union(Effects::EDIT).union(Effects::JOB);
    let asked = Effects::PERSIST
        .union(Effects::ACTUATE)
        .union(Effects::RESET)
        .union(Effects::DESTRUCTIVE)
        .union(Effects::OUTBOUND);
    let mut rules = vec![
        rule(ActorMatch::Kind(ActorKind::Person), PERSON_ASKED, Decision::Ask),
        rule(ActorMatch::Kind(ActorKind::Person), all, Decision::Allow),
    ];
    for kind in [ActorKind::Agent, ActorKind::Tool] {
        rules.push(rule(ActorMatch::Kind(kind), free, Decision::Allow));
        rules.push(rule(ActorMatch::Kind(kind), asked, Decision::Ask));
        rules.push(rule(ActorMatch::Kind(kind), Effects::PERMANENT, Decision::Refuse));
    }
    PolicyOwned {
        rules: MaxLen::new(rules).expect("the default has fewer rules than POLICY_RULES_MAX"),
    }
}

fn rule(actor: ActorMatch, effects: Effects, decision: Decision) -> RuleOwned {
    RuleOwned { actor, device: DeviceMatchOwned::Any, effects, decision }
}

/// What the policy decides for a call, and which of its effects asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Decided {
    /// The strictest decision over the call's effects.
    pub(crate) decision: Decision,
    /// The effects whose rule said Ask.
    pub(crate) asked: Effects,
}

/// The decision of `policy` for `actor` calling on `device` with `effects` (already [counted]). An effect no rule
/// matches is refused.
pub(crate) fn decide(policy: &PolicyOwned, actor: &ActorInfoOwned, device: Device<'_>, effects: Effects) -> Decided {
    let mut decided = Decided { decision: Decision::Allow, asked: Effects::NONE };
    for (bit, _) in Effects::NAMED.iter().filter(|(bit, _)| effects.contains(*bit)) {
        let found = policy.rules.iter().find(|rule| rule.effects.contains(*bit) && matches(rule, actor, device));
        let decision = found.map_or(Decision::Refuse, |rule| rule.decision);
        if decision == Decision::Ask {
            decided.asked = decided.asked.union(*bit);
        }
        decided.decision = strictest(decided.decision, decision);
    }
    decided
}

fn matches(rule: &RuleOwned, actor: &ActorInfoOwned, device: Device<'_>) -> bool {
    let actor_matches = match rule.actor {
        ActorMatch::Any => true,
        ActorMatch::Kind(kind) => kind == actor.kind,
        ActorMatch::One(id) => id == actor.id,
        ActorMatch::Unknown(_) => false,
    };
    actor_matches && device_matches(&rule.device, device)
}

/// Whether a rule's or a grant's device matches the device a call reaches.
pub(crate) fn device_matches(rule: &DeviceMatchOwned, device: Device<'_>) -> bool {
    match (rule, device) {
        (DeviceMatchOwned::Any, _) | (DeviceMatchOwned::App, Device::App) => true,
        (DeviceMatchOwned::Role(role), Device::Role(name)) => role.0.as_str() == name,
        _ => false,
    }
}

fn strictest(a: Decision, b: Decision) -> Decision {
    let rank = |d: Decision| match d {
        Decision::Allow => 0u8,
        Decision::Ask => 1,
        Decision::Refuse | Decision::Unknown(_) => 2,
    };
    if rank(b) > rank(a) { b } else { a }
}

#[cfg(test)]
mod tests {
    use super::{Device, PERSON_ASKED, counted, counted_for, decide, default_policy};
    use crate::tests::{agent, person};
    use sw_api_types::{ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, PolicyOwned, RoleOwned, RuleOwned};
    use ww_api::prelude::{MaxLen, UNib32};

    #[test]
    fn an_item_without_effects_counts_as_destructive() {
        assert_eq!(counted(Effects::NONE), Effects::DESTRUCTIVE);
        assert_eq!(counted(Effects::READ), Effects::READ);
        let unknown = Effects(ww_api::prelude::UNib32(1 << 20));
        assert!(counted(unknown).contains(Effects::DESTRUCTIVE), "a bit this build does not know");
    }

    #[test]
    fn the_default_asks_a_person_only_before_losing_something() {
        let policy = default_policy();
        let free = Effects::READ
            .union(Effects::EDIT)
            .union(Effects::ACTUATE)
            .union(Effects::OUTBOUND)
            .union(Effects::JOB);
        assert_eq!(decide(&policy, &person(), Device::Role("pw0"), free).decision, Decision::Allow);
        for (bit, name) in Effects::NAMED.iter().filter(|(bit, _)| PERSON_ASKED.contains(*bit)) {
            let decided = decide(&policy, &person(), Device::Role("pw0"), *bit);
            assert_eq!((decided.decision, decided.asked), (Decision::Ask, *bit), "{name}");
        }
        assert_eq!(decide(&policy, &person(), Device::App, Effects::NONE).decision, Decision::Allow, "nothing to ask");
    }

    #[test]
    fn a_person_runs_what_declares_no_effect_and_is_asked_about_an_unknown_one() {
        assert_eq!(counted_for(ActorKind::Person, Effects::NONE), Effects::NONE);
        assert_eq!(counted_for(ActorKind::Agent, Effects::NONE), Effects::DESTRUCTIVE, "agents as before");
        let later = Effects(UNib32(Effects::EDIT.bits() | 1 << 12));
        assert!(counted_for(ActorKind::Person, later).contains(Effects::DESTRUCTIVE));
    }

    #[test]
    fn the_default_asks_an_agent_before_it_acts() {
        let policy = default_policy();
        let agent = agent();
        let read_edit = Effects::READ.union(Effects::EDIT).union(Effects::JOB);
        assert_eq!(decide(&policy, &agent, Device::App, read_edit).decision, Decision::Allow);
        for bit in [
            Effects::PERSIST,
            Effects::ACTUATE,
            Effects::RESET,
            Effects::DESTRUCTIVE,
            Effects::OUTBOUND,
        ] {
            let decided = decide(&policy, &agent, Device::Role("pw0"), bit.union(Effects::READ));
            assert_eq!(decided.decision, Decision::Ask, "{bit:?}");
            assert_eq!(decided.asked, bit, "only the asking bit");
        }
        let permanent = Effects::PERMANENT.union(Effects::ACTUATE);
        assert_eq!(decide(&policy, &agent, Device::App, permanent).decision, Decision::Refuse, "refuse wins over ask");
    }

    #[test]
    fn an_effect_no_rule_matches_is_refused() {
        let only_reads = vec![RuleOwned {
            actor: ActorMatch::Any,
            device: DeviceMatchOwned::Any,
            effects: Effects::READ,
            decision: Decision::Allow,
        }];
        let policy = PolicyOwned { rules: MaxLen::new(only_reads).expect("one rule") };
        assert_eq!(decide(&policy, &person(), Device::App, Effects::READ).decision, Decision::Allow);
        assert_eq!(decide(&policy, &person(), Device::App, Effects::EDIT).decision, Decision::Refuse);
    }

    #[test]
    fn the_first_matching_rule_decides_per_device() {
        let role = RoleOwned(MaxLen::new("pw0".to_owned()).expect("short"));
        let rules = vec![
            RuleOwned {
                actor: ActorMatch::One(agent().id),
                device: DeviceMatchOwned::Role(role),
                effects: Effects::ACTUATE,
                decision: Decision::Allow,
            },
            RuleOwned {
                actor: ActorMatch::Any,
                device: DeviceMatchOwned::Any,
                effects: Effects::ACTUATE,
                decision: Decision::Ask,
            },
        ];
        let policy = PolicyOwned { rules: MaxLen::new(rules).expect("two rules") };
        assert_eq!(decide(&policy, &agent(), Device::Role("pw0"), Effects::ACTUATE).decision, Decision::Allow);
        assert_eq!(decide(&policy, &agent(), Device::Role("pw1"), Effects::ACTUATE).decision, Decision::Ask);
        assert_eq!(decide(&policy, &agent(), Device::App, Effects::ACTUATE).decision, Decision::Ask);
    }
}
