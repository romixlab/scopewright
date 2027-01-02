//! How a track of a project says an orientation, and how its thing stands at a time, for the views of this process (TL-385).

use crate::commands::Commands;
use sw_api_types::{SessionId, SessionTime, TrackId};
use sw_turns::{Convention, NoConvention, NoSearch, TurnAt};

impl Commands {
    /// What the numbers of `track` mean as an orientation in session `project`; `None` once that closed. To be asked again when the
    /// tracks of the project or what it keeps of the track changed, and at another [Self::looks_revision].
    pub fn convention_of(&self, project: SessionId, track: TrackId) -> Option<Result<Convention, NoConvention>> {
        let session = self.process.with_sessions(|sessions| sessions.get(project).cloned())?;
        let decoders = crate::session::lane_decoders(&self.process, &session);
        let captures = session.tapes().captures().clone();
        Some(Convention::of(&captures, &decoders, track))
    }

    /// Whether the data can tell what the numbers of `track` mean in session `project`, by `session.orientations.find` (TL-386); `None`
    /// once that closed.
    ///
    /// # Errors
    ///
    /// The reason why not.
    pub fn may_find_orientation(&self, project: SessionId, track: TrackId) -> Option<Result<(), NoSearch>> {
        let session = self.process.with_sessions(|sessions| sessions.get(project).cloned())?;
        let decoders = crate::session::lane_decoders(&self.process, &session);
        let captures = session.tapes().captures().clone();
        Some(sw_turns::may_find(&captures, &decoders, track))
    }

    /// How the thing that turns by `convention` stands `at` a time of session `project`, read now; `None` once that closed.
    ///
    /// # Errors
    ///
    /// In words, when the project does not read.
    pub fn turn_at(&self, project: SessionId, convention: &Convention, at: SessionTime) -> Option<Result<TurnAt, String>> {
        let session = self.process.with_sessions(|sessions| sessions.get(project).cloned())?;
        Some(convention.at(&*session, at).map_err(|why| why.to_string()))
    }
}
