//! A hand-over from the timeline to an agent in a tile (AI-29): a link to what it is about and a line on its prompt.

use crate::Commands;
use crate::links;
use sw_agent::{Preset, TellError, TileId};
use sw_api_types::{LimitError, TargetOwned};
use sw_view_api::{MARKER_NAME_MAX, ViewError};
use ww_api::prelude::MaxLen;

/// What is handed to an agent.
#[derive(Debug, Clone, PartialEq)]
pub struct HandOver {
    /// What the link leads to.
    pub target: TargetOwned,
    /// The link's name, cut to [MARKER_NAME_MAX] bytes: "I2C1".
    pub name: String,
    /// What it is, in a few words: "I2C1, 12.4 to 13.1 ms, 38 transfers".
    pub what: String,
}

/// Why nothing was handed over.
#[derive(Debug, Clone, PartialEq)]
pub enum HandOverError {
    /// No link could be made.
    Link(ViewError),
    /// The agent takes no line.
    Tell(TellError),
}

impl core::fmt::Display for HandOverError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Link(why) => write!(f, "no link was made: {why:?}"),
            Self::Tell(why) => write!(f, "the agent took no line: {why}"),
        }
    }
}

impl core::error::Error for HandOverError {}

impl Commands {
    /// The agents a hand-over from the focused session can go to, each with its name. A shell is none.
    pub fn agents_here(&self) -> Vec<(TileId, String)> {
        let here = self.focused();
        let seats = self.agents().seats().into_iter();
        seats
            .filter(|seat| seat.session == here && seat.preset != Preset::Shell)
            .map(|seat| (seat.tile, seat.name))
            .collect()
    }

    /// Puts `what` with a link to it on the prompt of the agent in `tile`; the person presses Enter.
    ///
    /// # Errors
    ///
    /// [HandOverError] when the session has no room for a link, or the agent ended or reads nothing.
    pub fn hand_over(&self, tile: TileId, what: HandOver) -> Result<(), HandOverError> {
        let mut name = what.name;
        name.truncate(name.floor_char_boundary(MARKER_NAME_MAX));
        let too_long = ViewError::Limit {
            limit: LimitError::TooMany { max: u32::try_from(MARKER_NAME_MAX).unwrap_or(u32::MAX) },
        };
        let name = MaxLen::new(name).map_err(|_text| HandOverError::Link(too_long))?;
        let link = links::made(&self.process, self.focused(), (what.target, name)).map_err(HandOverError::Link)?;
        let line = sw_agent::line_of(&link, &what.what);
        self.agents().tell(tile, &line).map_err(HandOverError::Tell)
    }
}
