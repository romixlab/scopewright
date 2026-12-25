//! What waits for an agent: the person started one from the menu of a drawing, and its prompt is not ready yet. The link
//! goes there by itself then; the app never presses Enter, and takes neither the keyboard nor the front.

use sw_across::WindowId;
use sw_agent::{TellError, TileId};
use sw_api::sw_api_types::SessionId;
use sw_api::sw_view_api::LinkId;
use sw_commands::{AreaHold, Commands, HandOver, HandOverError};
use ww_si::{Count, units};

use super::board::Spot;

/// Most that wait for an agent at once.
pub(super) const WAITS_MAX: usize = 16;

/// Frames of the app a tile that was open may be missing before it counts as closed: one that moves between windows is
/// in none for a moment.
const MISSING_FRAMES_MAX: Count<units::Frame, u16> = Count::new(30);

/// Frames of the app a new tile may take to open.
const OPENING_FRAMES_MAX: Count<units::Frame, u16> = Count::new(600);

/// A wait, told from the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct WaitId(pub(super) u64);

/// What the agent gets.
pub(super) enum What {
    /// An area. The wait holds it.
    Area(AreaHold),
    /// The selection of a timeline.
    Selection(SessionId, HandOver),
}

/// Something that waits for the agent in a tile.
pub(super) struct Wait {
    pub(super) id: WaitId,
    pub(super) tile: TileId,
    /// The window that is told of it.
    pub(super) window: WindowId,
    pub(super) what: What,
    /// Where it was drawn; `None` for the selection of a timeline, which shows itself.
    pub(super) spot: Option<Spot>,
    pub(super) watch: Watch,
}

impl Wait {
    /// Puts the link on the prompt of the agent.
    pub(super) fn give(&self, commands: &Commands) -> Result<LinkId, HandOverError> {
        match &self.what {
            What::Area(area) => commands.give_area(area.id(), self.tile),
            What::Selection(session, what) => commands.hand_to(*session, self.tile, what.clone()),
        }
    }
}

/// How long the tile of a wait has been missing.
#[derive(Debug, Default)]
pub(super) struct Watch {
    was_open: bool,
    missing: Count<units::Frame, u16>,
}

/// What a frame finds of the tile of a wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Seen {
    /// It is open.
    Open,
    /// It is missing, maybe for a moment.
    Missing,
    /// It closed.
    Closed,
}

impl Watch {
    /// Takes in whether the tile `is_open` in this frame.
    pub(super) fn frame(&mut self, is_open: bool) -> Seen {
        if is_open {
            *self = Self { was_open: true, missing: Count::new(0) };
            return Seen::Open;
        }
        self.missing = self.missing.saturating_add(Count::new(1));
        let max = if self.was_open { MISSING_FRAMES_MAX } else { OPENING_FRAMES_MAX };
        if self.missing > max { Seen::Closed } else { Seen::Missing }
    }
}

/// What becomes of a wait whose hand-over was answered.
#[derive(Debug, PartialEq)]
pub(super) enum Next {
    /// The agent is not there yet, or its prompt is not ready.
    Wait,
    /// The link is on its prompt.
    Given(LinkId),
    /// It is over, and the person is told why.
    Refused(String),
}

/// What `answer` means for a wait.
pub(super) fn next(answer: Result<LinkId, HandOverError>) -> Next {
    match answer {
        Ok(link) => Next::Given(link),
        // the tile is open: a program that ended there can be started again
        Err(HandOverError::Tell(TellError::Busy | TellError::Ended)) => Next::Wait,
        Err(why) => Next::Refused(why.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `watch` says after `frames` frames without the tile.
    fn missing(watch: &mut Watch, frames: u16) -> Seen {
        (0..frames).map(|_| watch.frame(false)).last().expect("at least one frame")
    }

    #[test]
    fn a_tile_that_moves_between_windows_did_not_close() {
        let mut watch = Watch::default();
        assert_eq!(watch.frame(true), Seen::Open);
        assert_eq!(missing(&mut watch, MISSING_FRAMES_MAX.get()), Seen::Missing);
        assert_eq!(watch.frame(true), Seen::Open, "it is there again");
        assert_eq!(missing(&mut watch, MISSING_FRAMES_MAX.get()), Seen::Missing, "counted anew");
        assert_eq!(watch.frame(false), Seen::Closed);
    }

    #[test]
    fn a_new_tile_has_longer_to_open() {
        let mut watch = Watch::default();
        assert_eq!(missing(&mut watch, OPENING_FRAMES_MAX.get()), Seen::Missing);
        assert_eq!(watch.frame(false), Seen::Closed, "but not for ever");
    }

    #[test]
    fn it_waits_for_the_prompt_and_for_nothing_else() {
        assert_eq!(next(Ok(LinkId(3))), Next::Given(LinkId(3)));
        assert_eq!(next(Err(HandOverError::Tell(TellError::Busy))), Next::Wait);
        assert_eq!(next(Err(HandOverError::Tell(TellError::Ended))), Next::Wait);
        assert_eq!(next(Err(HandOverError::Shell)), Next::Refused("a shell is no agent".to_owned()));
        let none = "the area is of no project, and a link leads into one".to_owned();
        assert_eq!(next(Err(HandOverError::NoProject)), Next::Refused(none));
    }
}
