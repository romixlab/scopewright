//! How the gate rules a call on data and what it shows of one (DATA-9): what [crate::asks], [crate::shown] and
//! [crate::calls] answer.

use sw_actors::{DataReason, Rights};
use sw_api_types::Effects;

/// How a call is ruled as one on data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnData {
    /// As any other: it is none on data, a person's, or one the setting says nothing of.
    AsAny,
    /// It asks the person first.
    Asks(DataReason),
    /// It asks the person each time, whoever calls, a person too.
    AsksAnyone,
    /// The setting asks nothing, and stands in for the built-in policy.
    Settled,
}

impl OnData {
    /// What decides the call, where `by_itself` would.
    pub fn rights(self, by_itself: Rights) -> Rights {
        match (self, by_itself) {
            (Self::Asks(_), Rights::Policy) => Rights::Asks,
            (Self::AsksAnyone, _) => Rights::AsksAnyone,
            (Self::Settled, Rights::Policy) => Rights::Settled(Effects::PERSIST),
            _ => by_itself,
        }
    }
}

/// What the gate shows of a call on data, and what it leaves for its command.
#[derive(Debug, Default)]
pub struct Shown {
    /// The state the call was let run on; empty for a person's, and for one that looks at none.
    pub mark: Vec<u8>,
    /// What the call asks in words, where it asks.
    pub says: String,
}
