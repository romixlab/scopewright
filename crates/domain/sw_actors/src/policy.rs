//! A policy's decision for one call: the first matching rule per effect, the strictest over the call's effects.

use sw_api_types::{ActorInfoOwned, ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, PolicyOwned, RuleOwned};
use ww_api::prelude::MaxLen;

/// What a call reaches: the app itself, or the device mounted under a role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device<'a> {
    /// A command of the app that reaches no device.
    App,
    /// The device mounted under a role.
    Role {
        /// The role.
        name: &'a str,
        /// The hub's key of the device; `None` for one not from the hub.
        key: Option<&'a str>,
    },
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
/// undone, and those that weaken a protection. Only a caller that shows the question where the call was made holds the call (DEV-27).
pub const PERSON_ASKED: Effects = Effects::DESTRUCTIVE
    .union(Effects::PERMANENT)
    .union(Effects::RESET)
    .union(Effects::PERSIST)
    .union(Effects::UNPROTECT);

/// The effects a person alone causes, by hand: no script has them, and no yes to an agent is kept for them. A device
/// cannot tell a person from a program, so nothing after this says no to a weaker protection.
const BY_HAND: [Effects; 2] = [Effects::PERMANENT, Effects::UNPROTECT];

/// Whether `effects` has one that a person alone causes, by hand.
pub(crate) fn is_by_hand(effects: Effects) -> bool {
    BY_HAND.iter().any(|effect| effects.contains(*effect))
}

/// The built-in policy: a person is asked for destructive, permanent, reset, persist and unprotect ([PERSON_ASKED]) and may
/// do the rest; an agent or a tool may read, edit and run jobs, is asked for persist, actuate, reset, destructive
/// and outbound, and is refused permanent and unprotect.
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
        for effects in BY_HAND {
            rules.push(rule(ActorMatch::Kind(kind), effects, Decision::Refuse));
        }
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
    /// Those of `asked` whose rule is none of [default_policy]'s: a person wrote it.
    pub(crate) written: Effects,
}

impl Decided {
    /// Allowed, with nothing to ask.
    pub(crate) const ALLOWED: Self = Self {
        decision: Decision::Allow,
        asked: Effects::NONE,
        written: Effects::NONE,
    };
    /// Refused.
    pub(crate) const REFUSED: Self = Self { decision: Decision::Refuse, ..Self::ALLOWED };
}

/// Whether `rule` stands in the built-in policy too, word for word.
fn is_built_in(rule: &RuleOwned) -> bool {
    default_policy().rules.iter().any(|own| own == rule)
}

/// The policy in force, and for each rule that names a role the device the role had when the rule was set.
///
/// A rule speaks of the device the person saw under the role. So an Allow holds for that device under that name alone:
/// another device there is asked about. An Ask or a Refuse holds for the name, and for that device under any other name.
pub(crate) struct Rules {
    policy: PolicyOwned,
    /// The hub's key per rule of `policy`; `None` for a rule that names no role or one without a device yet.
    keys: Vec<Option<String>>,
}

impl Rules {
    /// `policy` with the devices `key_of` gives its roles.
    pub(crate) fn new(policy: PolicyOwned, key_of: impl Fn(&str) -> Option<String>) -> Self {
        let keys = policy.rules.iter().map(|rule| role_of(&rule.device).and_then(&key_of)).collect();
        Self { policy, keys }
    }

    pub(crate) fn policy(&self) -> &PolicyOwned {
        &self.policy
    }

    /// Replaces the policy. A rule that stays as it was keeps its device; whether anything changed.
    pub(crate) fn replace(&mut self, policy: PolicyOwned, key_of: impl Fn(&str) -> Option<String>) -> bool {
        let mut next = Self::new(policy, key_of);
        for (rule, key) in next.policy.rules.iter().zip(&mut next.keys) {
            let kept = self.policy.rules.iter().zip(&self.keys).find(|(old, _)| *old == rule);
            if let Some((_, Some(device))) = kept {
                *key = Some(device.clone());
            }
        }
        let changed = next.policy != self.policy;
        *self = next;
        changed
    }

    /// Notes that `role` has the device of `key` now: an Allow set for another device becomes an Ask, so the policy
    /// shows what it does. Whether a rule changed.
    pub(crate) fn device_moved(&mut self, role: &str, key: &str) -> bool {
        let mut changed = false;
        let mut rules = self.policy.rules.clone().into_inner();
        for (rule, of) in rules.iter_mut().zip(&mut self.keys) {
            if role_of(&rule.device) != Some(role) {
                continue;
            }
            if rule.decision == Decision::Allow && of.as_deref() != Some(key) {
                rule.decision = Decision::Ask;
                changed = true;
            }
            of.get_or_insert_with(|| key.to_owned());
        }
        if changed {
            self.policy.rules = MaxLen::new(rules).expect("as many rules as before");
        }
        changed
    }
}

/// The role a rule or a grant names.
pub(crate) fn role_of(device: &DeviceMatchOwned) -> Option<&str> {
    match device {
        DeviceMatchOwned::Role(role) => Some(role.0.as_str()),
        DeviceMatchOwned::Any | DeviceMatchOwned::App | DeviceMatchOwned::Unknown(_) => None,
    }
}

/// The decision of `rules` for `actor` calling on `device` with `effects` (already [counted]). An effect no rule
/// matches is refused.
pub(crate) fn decide(rules: &Rules, actor: &ActorInfoOwned, device: Device<'_>, effects: Effects) -> Decided {
    let mut decided = Decided::ALLOWED;
    for (bit, _) in Effects::NAMED.iter().filter(|(bit, _)| effects.contains(*bit)) {
        let mut each = rules.policy.rules.iter().zip(&rules.keys);
        let ruled = each.find_map(|(rule, key)| {
            let concerns = rule.effects.contains(*bit) && actor_matches(rule.actor, actor);
            let decision = concerns.then(|| says(rule, key.as_deref(), device)).flatten()?;
            Some((rule, decision))
        });
        let decision = ruled.map_or(Decision::Refuse, |(_, decision)| decision);
        if let Some((rule, Decision::Ask)) = ruled {
            decided.asked = decided.asked.union(*bit);
            if !is_built_in(rule) {
                decided.written = decided.written.union(*bit);
            }
        }
        decided.decision = strictest(decided.decision, decision);
    }
    decided
}

fn actor_matches(rule: ActorMatch, actor: &ActorInfoOwned) -> bool {
    match rule {
        ActorMatch::Any => true,
        ActorMatch::Kind(kind) => kind == actor.kind,
        ActorMatch::One(id) => id == actor.id,
        ActorMatch::Unknown(_) => false,
    }
}

/// What `rule`, set for the device of `of`, decides for a call on `device`; `None` when it does not concern it.
fn says(rule: &RuleOwned, of: Option<&str>, device: Device<'_>) -> Option<Decision> {
    let (DeviceMatchOwned::Role(role), Device::Role { name, key }) = (&rule.device, device) else {
        return covers(&rule.device, of, device).then_some(rule.decision);
    };
    let (same_name, same_device) = (role.0.as_str() == name, of == key);
    match rule.decision {
        Decision::Allow if same_name => Some(if same_device { Decision::Allow } else { Decision::Ask }),
        Decision::Allow => None,
        stricter => (same_name || (of.is_some() && same_device)).then_some(stricter),
    }
}

/// Whether leave for `allowed`, whose role had the device of `of`, covers a call on `device`: a role alone is not
/// enough, it must have the same device still.
pub(crate) fn covers(allowed: &DeviceMatchOwned, of: Option<&str>, device: Device<'_>) -> bool {
    match (allowed, device) {
        (DeviceMatchOwned::Any, _) | (DeviceMatchOwned::App, Device::App) => true,
        (DeviceMatchOwned::Role(role), Device::Role { name, key }) => role.0.as_str() == name && of == key,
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
    use super::{BY_HAND, Device, PERSON_ASKED, Rules, counted, counted_for, decide, default_policy};
    use crate::tests::{agent, device, person, role};
    use sw_api_types::{ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, PolicyOwned, RoleOwned, RuleOwned};
    use ww_api::prelude::{MaxLen, UNib32};

    fn rules(policy: PolicyOwned) -> Rules {
        Rules::new(policy, |_| None)
    }

    /// Agents' actuate on pw0, whose device is `key` when the rule is set, is decided as `decision`; elsewhere `rest`.
    fn on_pw0(decision: Decision, rest: Decision, key: Option<&str>) -> Rules {
        let rule = |device, decision| RuleOwned {
            actor: ActorMatch::Any,
            device,
            effects: Effects::ACTUATE,
            decision,
        };
        let each = vec![
            rule(DeviceMatchOwned::Role(role("pw0")), decision),
            rule(DeviceMatchOwned::Any, rest),
        ];
        let policy = PolicyOwned { rules: MaxLen::new(each).expect("two rules") };
        Rules::new(policy, |_| key.map(str::to_owned))
    }

    fn actuates(rules: &Rules, on: Device<'_>) -> Decision {
        decide(rules, &agent(), on, Effects::ACTUATE).decision
    }

    #[test]
    fn an_allow_of_a_role_holds_for_the_device_it_had() {
        let mut rules = on_pw0(Decision::Allow, Decision::Refuse, Some("usb:a"));
        assert_eq!(actuates(&rules, device("pw0", Some("usb:a"))), Decision::Allow);
        assert_eq!(actuates(&rules, device("pw0", Some("usb:b"))), Decision::Ask, "another device under the name");
        assert_eq!(actuates(&rules, device("pw1", Some("usb:a"))), Decision::Refuse, "the device under another name");
        assert!(!rules.device_moved("pw0", "usb:a"), "the same device came back");
        assert!(rules.device_moved("pw0", "usb:b"));
        let shown = rules.policy().rules.first().map(|rule| rule.decision);
        assert_eq!(shown, Some(Decision::Ask), "the policy shows what it does");
    }

    #[test]
    fn a_refuse_of_a_role_holds_for_the_name_and_the_device() {
        let mut rules = on_pw0(Decision::Refuse, Decision::Allow, None);
        assert!(!rules.device_moved("pw0", "usb:a"), "its first device");
        assert_eq!(actuates(&rules, device("pw0", Some("usb:b"))), Decision::Refuse, "whatever has the name");
        assert_eq!(actuates(&rules, device("pw1", Some("usb:a"))), Decision::Refuse, "the device under another name");
        assert_eq!(actuates(&rules, device("pw1", Some("usb:c"))), Decision::Allow);
        let again = rules.policy().clone();
        assert!(!rules.replace(again, |_| Some("usb:b".to_owned())), "nothing changed");
        assert_eq!(
            actuates(&rules, device("pw1", Some("usb:a"))),
            Decision::Refuse,
            "a rule that stays keeps its device"
        );
    }

    #[test]
    fn an_item_without_effects_counts_as_destructive() {
        assert_eq!(counted(Effects::NONE), Effects::DESTRUCTIVE);
        assert_eq!(counted(Effects::READ), Effects::READ);
        let unknown = Effects(ww_api::prelude::UNib32(1 << 20));
        assert!(counted(unknown).contains(Effects::DESTRUCTIVE), "a bit this build does not know");
    }

    #[test]
    fn the_default_asks_a_person_only_before_losing_something() {
        let policy = rules(default_policy());
        let free = Effects::READ
            .union(Effects::EDIT)
            .union(Effects::ACTUATE)
            .union(Effects::OUTBOUND)
            .union(Effects::JOB);
        assert_eq!(decide(&policy, &person(), device("pw0", None), free).decision, Decision::Allow);
        for (bit, name) in Effects::NAMED.iter().filter(|(bit, _)| PERSON_ASKED.contains(*bit)) {
            let decided = decide(&policy, &person(), device("pw0", None), *bit);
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
        let policy = rules(default_policy());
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
            let decided = decide(&policy, &agent, device("pw0", None), bit.union(Effects::READ));
            assert_eq!(decided.decision, Decision::Ask, "{bit:?}");
            assert_eq!(decided.asked, bit, "only the asking bit");
        }
        for by_hand in BY_HAND {
            let decided = decide(&policy, &agent, Device::App, by_hand.union(Effects::ACTUATE));
            assert_eq!(decided.decision, Decision::Refuse, "refuse wins over ask: {by_hand:?}");
        }
    }

    #[test]
    fn an_effect_no_rule_matches_is_refused() {
        let only_reads = vec![RuleOwned {
            actor: ActorMatch::Any,
            device: DeviceMatchOwned::Any,
            effects: Effects::READ,
            decision: Decision::Allow,
        }];
        let policy = rules(PolicyOwned { rules: MaxLen::new(only_reads).expect("one rule") });
        assert_eq!(decide(&policy, &person(), Device::App, Effects::READ).decision, Decision::Allow);
        assert_eq!(decide(&policy, &person(), Device::App, Effects::EDIT).decision, Decision::Refuse);
    }

    #[test]
    fn the_first_matching_rule_decides_per_device() {
        let role = RoleOwned(MaxLen::new("pw0".to_owned()).expect("short"));
        let each = vec![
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
        let policy = rules(PolicyOwned { rules: MaxLen::new(each).expect("two rules") });
        assert_eq!(decide(&policy, &agent(), device("pw0", None), Effects::ACTUATE).decision, Decision::Allow);
        assert_eq!(decide(&policy, &agent(), device("pw1", None), Effects::ACTUATE).decision, Decision::Ask);
        assert_eq!(decide(&policy, &agent(), Device::App, Effects::ACTUATE).decision, Decision::Ask);
    }
}
