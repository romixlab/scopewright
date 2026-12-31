//! An open tile and who looks at it: what one sees without asking the person.

use sw_agent::TileId;
use sw_api_types::{SessionId, TILE_TITLE_MAX, TileNumber};
use sw_session_host::calls::cut;

/// An open tile, as the app has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileSeen {
    /// Its number.
    pub tile: TileNumber,
    /// The project it is of; `None` for one of no project.
    pub project: Option<SessionId>,
    /// What it is headed.
    pub title: String,
    /// The program it shows, for a tile with a terminal.
    pub terminal: Option<Terminal>,
    /// Whether it is on screen.
    pub is_shown: bool,
}

impl TileSeen {
    /// Its title, cut to what `tiles` answers.
    pub fn short_title(&self) -> &str {
        cut(&self.title, TILE_TITLE_MAX)
    }
}

/// The terminal of a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminal {
    /// Of the program in this tile.
    Of(TileId),
    /// Of no program that ran yet.
    Unused,
}

/// Who looks at a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Viewer {
    /// A person, or a caller the person allowed this picture.
    Allowed,
    /// An agent or a tool.
    Agent {
        /// The tile it runs in; `None` for one outside the app.
        own: Option<TileId>,
    },
}

impl Viewer {
    /// The tile an agent runs in; `None` for a person and for an agent outside the app.
    pub fn own(&self) -> Option<TileId> {
        match self {
            Self::Allowed => None,
            Self::Agent { own, .. } => *own,
        }
    }

    /// Whether it sees `tile` without asking the person.
    pub fn sees(&self, tile: &TileSeen) -> bool {
        let Self::Agent { own } = self else { return true };
        match tile.terminal {
            // it may work in every open project
            None => tile.project.is_some(),
            // the terminals stand in the app, not in a project: each is its own program's
            Some(Terminal::Of(of)) => *own == Some(of),
            Some(Terminal::Unused) => false,
        }
    }
}

/// Whose cameras a picture shows the frames of (CAM-3). A window the person let an agent see may still hold a camera they did
/// not, so it stands beside the [Viewer].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraLeave {
    /// Every project's: a person looks.
    All,
    /// This project's alone: the one the call is for, where the person let the agent see frames.
    Of(SessionId),
    /// Nobody's.
    None,
}

impl CameraLeave {
    /// Whether the frames of the cameras of `project` are seen.
    pub fn sees(self, project: Option<SessionId>) -> bool {
        match self {
            Self::All => true,
            Self::Of(own) => project == Some(own),
            Self::None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CameraLeave, SessionId};

    #[test]
    fn a_leave_is_for_one_project() {
        let (own, other) = (SessionId(1), SessionId(2));
        let sees = |leave: CameraLeave| [Some(own), Some(other), None].map(|project| leave.sees(project));
        assert_eq!(sees(CameraLeave::All), [true; 3]);
        assert_eq!(sees(CameraLeave::Of(own)), [true, false, false]);
        assert_eq!(sees(CameraLeave::None), [false; 3]);
    }
}
