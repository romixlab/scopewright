//! A project's own colour (PLAT-8): the default a session takes when it opens with none of its own, and
//! `session.set_colour`, which a tab's menu calls on the project it belongs to.

use crate::Commands;
use crate::calls::{invalid, tape_error};
use crate::compare;
use crate::process::Process;
use sw_api_types::{ProjectId, SessionId};
use sw_session_api::{ChangeKind, PROJECT_COLOURS_MAX, SessionError};
use wire_weaver::call::CallError;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

impl Commands {
    /// The colour of `project`'s open session; `None` for one closed, or with none of its own, for eventfull's
    /// lane heads and source badges (TRK-22).
    pub fn project_colour(&self, project: ProjectId) -> Option<u8> {
        compare::holder(&self.process, project).and_then(|session| session.colour())
    }
}

/// The first index of `0..PROJECT_COLOURS_MAX` that `used` holds the fewest times, lowest first: the default for
/// a session opened while the sessions already open hold `used`.
pub(crate) fn default_colour(used: &[u8]) -> u8 {
    (0..PROJECT_COLOURS_MAX)
        .min_by_key(|index| used.iter().filter(|held| **held == *index).count())
        .unwrap_or(0)
}

/// Gives session `id` colour `index`, refused past [`PROJECT_COLOURS_MAX`] or for no such session.
pub(crate) fn set_colour(process: &Process, id: SessionId, index: u8) -> Reply<()> {
    if index >= PROJECT_COLOURS_MAX {
        return Err(invalid(1, "no such colour in the host's palette"));
    }
    let session = process
        .with_sessions(|sessions| sessions.get(id).cloned())
        .ok_or_else(|| invalid(0, "no such session"))?;
    session.change_tapes(|tapes| tapes.set_colour(index)).map_err(tape_error)?;
    process.note(ChangeKind::Sessions);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::default_colour;

    #[test]
    fn the_default_is_the_least_used_colour_lowest_first() {
        assert_eq!(default_colour(&[]), 0);
        assert_eq!(default_colour(&[0]), 1);
        assert_eq!(default_colour(&[1, 0]), 2);
        assert_eq!(default_colour(&[0, 0, 1, 2, 3, 4]), 1, "every colour used, the least used and lowest");
    }
}
