//! The project a call, a grant or an approval is for: what is allowed in one project counts in no other.

use crate::{Actors, State};
use sw_api_types::SessionId;

/// Which of the projects of a session it is, in the order they were open in it: the only session of the process goes on
/// with a new project when its own closes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Nth(pub u32);

/// One open project of the process, never the same as one before it: its session, and which of the session's it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProjectKey {
    /// The session.
    pub session: SessionId,
    /// Which of its projects.
    pub nth: Nth,
}

impl Ord for ProjectKey {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.to_bits().cmp(&other.to_bits())
    }
}

impl PartialOrd for ProjectKey {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// How many bits of a key as a number tell the project of the session; the session is above them.
const NTH_BITS: u32 = 32;

impl ProjectKey {
    /// The project as one number, which the gate hands to the command it lets run.
    // spirit-level: allow(exact-units-plain-number) two ids packed into the number a principal is
    pub fn to_bits(self) -> u64 {
        (u64::from(self.session.0) << NTH_BITS) | u64::from(self.nth.0)
    }

    /// The project of [Self::to_bits]; `None` for a number that names no session.
    // spirit-level: allow(exact-units-plain-number) two ids packed into the number a principal is
    pub fn from_bits(bits: u64) -> Option<Self> {
        let session = u32::try_from(bits >> NTH_BITS).ok().filter(|session| *session != 0)?;
        let nth = u32::try_from(bits & u64::from(u32::MAX)).ok()?;
        Some(Self { session: SessionId(session), nth: Nth(nth) })
    }
}

/// A project with its name, as a question or a grant shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named<'a> {
    /// The project.
    pub key: ProjectKey,
    /// Its name.
    pub name: &'a str,
}

impl Actors {
    /// Ends what was allowed or asked for `project`, which closes: its grants, and the calls that wait for it.
    pub fn project_closed(&self, project: ProjectKey) {
        self.change(|state: &mut State| {
            state.grants.end_project(project);
            state.approvals.end_project(project);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Nth, ProjectKey};
    use sw_api_types::SessionId;

    #[test]
    fn a_project_comes_back_from_its_number() {
        for (session, nth) in [(1, 0), (1, 1), (7, u32::MAX), (u32::MAX, 3)] {
            let key = ProjectKey { session: SessionId(session), nth: Nth(nth) };
            assert_eq!(ProjectKey::from_bits(key.to_bits()), Some(key));
        }
        assert_eq!(ProjectKey::from_bits(5), None, "no session has the number 0");
    }
}
