//! Who looks at what the app shows, and which tiles they see without asking the person (AI-33).

use sw_agent::TileId;
use sw_api_types::{SessionId, TileNumber};
use sw_picture_api::TILE_TITLE_MAX;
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
        /// The project it works on.
        session: SessionId,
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
        let Self::Agent { session, own } = self else { return true };
        let is_open = match tile.terminal {
            None => true,
            Some(Terminal::Of(of)) => *own == Some(of),
            Some(Terminal::Unused) => false,
        };
        is_open && tile.project == Some(*session)
    }
}
