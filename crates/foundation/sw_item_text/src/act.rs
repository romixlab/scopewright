//! An act as text: one line and its facts, the same wherever a person or an agent reads it.

use crate::act::{ActOwned, Authority, OutcomeOwned};

impl OutcomeOwned {
    /// How the act ended, in a word or two.
    #[must_use]
    pub fn said(&self) -> &'static str {
        match self {
            OutcomeOwned::Ok => "ok",
            OutcomeOwned::Failed { .. } => "failed",
            OutcomeOwned::Denied => "denied",
            OutcomeOwned::Cancelled => "cancelled",
            OutcomeOwned::TimedOut => "timed out",
            OutcomeOwned::Unknown(_) => "of a later version",
        }
    }
}

impl ActOwned {
    /// The command's path, with the outcome when it did not succeed.
    #[must_use]
    pub fn line(&self) -> String {
        let path = self.path.as_str();
        match &self.outcome {
            OutcomeOwned::Ok => path.to_owned(),
            outcome => format!("{path}: {}", outcome.said()),
        }
    }

    /// What the act's details show below its line, by name.
    #[must_use]
    pub fn facts(&self) -> Vec<(&'static str, String)> {
        let mut facts = vec![("outcome", self.outcome.said().to_owned())];
        if let OutcomeOwned::Failed { error } = &self.outcome {
            facts.push(("error", error.as_str().to_owned()));
        }
        if let Some(role) = &self.role {
            facts.push(("device", role.as_str().to_owned()));
        }
        facts.push(("actor", format!("{:016x}", self.actor.0)));
        let allowed = match self.via {
            Authority::Policy => "the policy".to_owned(),
            Authority::Grant(grant) => format!("grant {}", grant.0),
            Authority::Approval(approval) => format!("approval {}", approval.0),
            Authority::Unknown(_) => "a rule of a later version".to_owned(),
        };
        facts.push(("allowed by", allowed));
        if let Some(approver) = self.approver {
            facts.push(("approved by", format!("{:016x}", approver.0)));
        }
        facts.push(("effects", ww_self::Effects(self.effects.0).to_string()));
        if !self.args.as_str().is_empty() {
            facts.push(("arguments", self.args.as_str().to_owned()));
        }
        facts
    }
}

#[cfg(test)]
mod tests {
    use crate::act::{ActOwned, Authority, Effects, GrantNumber, OutcomeOwned};
    use eventfull_core::ActorId;
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    fn act(outcome: OutcomeOwned) -> ActOwned {
        ActOwned {
            start: Nanos::new(5),
            end: Nanos::new(9),
            actor: ActorId(1),
            approver: Some(ActorId(2)),
            via: Authority::Grant(GrantNumber(3)),
            role: Some(MaxLen::new("pw0".to_owned()).expect("short")),
            path: MaxLen::new("devices.pw0.plug.vbus_cycle".to_owned()).expect("short"),
            args: MaxLen::new(String::new()).expect("empty"),
            effects: Effects(ww_self::Effects::ACTUATE.0),
            outcome,
        }
    }

    #[test]
    fn a_line_names_the_outcome_only_when_it_is_no_success() {
        assert_eq!(act(OutcomeOwned::Ok).line(), "devices.pw0.plug.vbus_cycle");
        assert_eq!(act(OutcomeOwned::Denied).line(), "devices.pw0.plug.vbus_cycle: denied");
    }

    #[test]
    fn the_facts_tell_who_acted_and_what_allowed_it() {
        let error = MaxLen::new("no such plug".to_owned()).expect("short");
        let facts = act(OutcomeOwned::Failed { error }).facts();
        let facts: Vec<_> = facts.iter().map(|(name, text)| (*name, text.as_str())).collect();
        let expected = [
            ("outcome", "failed"),
            ("error", "no such plug"),
            ("device", "pw0"),
            ("actor", "0000000000000001"),
            ("allowed by", "grant 3"),
            ("approved by", "0000000000000002"),
            ("effects", "actuate"),
        ];
        assert_eq!(facts, expected);
    }
}
