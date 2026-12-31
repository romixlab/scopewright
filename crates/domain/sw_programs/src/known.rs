//! What the person knows of the withdrawn programs (DATA-23): which they allowed by hand after they read why it was withdrawn,
//! and of which a window told them.
//!
//! It is a file of its own beside the list of allowed programs, whose form older versions read. An entry of that list does not
//! say when it was made, so one of a withdrawn program counts only with a line here. A line names the day of the withdrawal
//! too: a program that is withdrawn anew, for another reason, asks anew. The file allows nothing by itself, so one that does
//! not read counts as empty.

use crate::withdrawn::{Day, Withdrawal, WithdrawnList, is_hash};
use eventfull_module_host::ModuleHash;
use std::collections::BTreeSet;
use std::sync::Arc;

/// What stands between the parts of a line.
const BETWEEN: &str = "  ";
/// The word of a program that the person allowed all the same.
const ALLOWED: &str = "allowed";
/// The word of one the person was told of.
const TOLD: &str = "told";

/// What the person knows, each line without its end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Known(BTreeSet<String>);

fn line(word: &str, hash: &str, since: &Day) -> String {
    format!("{word}{BETWEEN}{hash}{BETWEEN}{since}")
}

impl Known {
    /// What [Self::to_text] wrote; nothing where a line is not known or the last one is cut.
    pub(crate) fn parse(text: &str) -> Self {
        let is_known = |line: &str| {
            let mut parts = line.split(BETWEEN);
            let (word, hash, since) = (parts.next(), parts.next(), parts.next());
            matches!(word, Some(ALLOWED | TOLD))
                && hash.is_some_and(is_hash)
                && since.is_some_and(|day| Day::parse(day).is_some())
                && parts.next().is_none()
        };
        let is_whole = text.is_empty() || text.ends_with('\n');
        if is_whole && text.lines().all(is_known) {
            Self(text.lines().map(str::to_owned).collect())
        } else {
            Self::default()
        }
    }

    pub(crate) fn to_text(&self) -> String {
        self.0.iter().map(|line| format!("{line}\n")).collect()
    }

    /// Whether the person allowed the program of `hash` after they read of its `withdrawal`.
    pub(crate) fn is_allowed(&self, hash: &ModuleHash, withdrawal: &Withdrawal) -> bool {
        self.0.contains(&line(ALLOWED, &hash.to_string(), &withdrawal.since))
    }

    /// Drops that the person allowed a program that `list`, the text of the list of allowed programs, has no entry of: what
    /// they take back asks again as a withdrawn program.
    pub(crate) fn keep_listed(&mut self, list: &str) {
        let is_listed = |hash: &str| list.lines().any(|entry| entry.starts_with(hash));
        self.0.retain(|line| {
            let mut parts = line.split(BETWEEN);
            parts.next() != Some(ALLOWED) || parts.next().is_some_and(is_listed)
        });
    }

    /// Notes that they did. They know of it then, so nobody tells them.
    pub(crate) fn allow(&mut self, hash: &ModuleHash, withdrawal: &Withdrawal) {
        self.0.insert(line(ALLOWED, &hash.to_string(), &withdrawal.since));
        self.tell(hash, withdrawal);
    }

    /// Notes that the person is told of the `withdrawal` of the program of `hash`; `false` where they were before.
    pub(crate) fn tell(&mut self, hash: &ModuleHash, withdrawal: &Withdrawal) -> bool {
        self.0.insert(line(TOLD, &hash.to_string(), &withdrawal.since))
    }

    /// Whether they were told of it.
    pub(crate) fn is_told(&self, hash: &ModuleHash, withdrawal: &Withdrawal) -> bool {
        self.0.contains(&line(TOLD, &hash.to_string(), &withdrawal.since))
    }
}

/// How a program that Scopewright withdrew stands with the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Withdrawn {
    /// Which it is, why and since when.
    pub what: Withdrawal,
    /// Whether the person allowed it by hand after they read that. What they answered before does not count.
    pub is_allowed: bool,
}

/// The withdrawn programs beside what the person knows of them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Barred {
    pub(crate) list: Option<Arc<WithdrawnList>>,
    pub(crate) known: Known,
}

impl Barred {
    /// How the program of `hash` stands, where it is withdrawn.
    pub(crate) fn of(&self, hash: &ModuleHash) -> Option<Withdrawn> {
        let what = self.list.as_ref()?.of(hash)?;
        Some(Withdrawn {
            what: what.clone(),
            is_allowed: self.known.is_allowed(hash, what),
        })
    }

    /// Whether what the person allowed of the program of `hash` counts no more: it is withdrawn, and they did not answer since.
    pub(crate) fn bars(&self, hash: &ModuleHash) -> bool {
        self.of(hash).is_some_and(|withdrawn| !withdrawn.is_allowed)
    }
}
