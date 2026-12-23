//! Seats, tokens and ends.

use crate::support::{start, token};
use futures_lite::future::{block_on, poll_once};
use sw_agent::{AGENTS_MAX, Agents, Phase, TellError, TileId};
use sw_api_types::SessionId;

#[test]
fn a_token_is_good_while_its_program_runs() {
    let agents = Agents::default();
    let (shown, program) = start(&agents, 1, 1);
    let mut held = Box::pin(agents.hold(&token(1)).expect("it runs").ended());
    assert!(block_on(poll_once(held.as_mut())).is_none(), "the connection goes on");
    assert!(agents.hold(&token(2)).is_none(), "a token of no tile");
    agents.tell(TileId(1), "[sw:1 I2C1]").expect("it takes a line");
    assert_eq!(program.lines(), ["[sw:1 I2C1]"]);
    agents.end(TileId(1));
    block_on(held);
    assert!(agents.hold(&token(1)).is_none(), "its token is spent");
    assert_eq!(agents.tell(TileId(1), "x"), Err(TellError::Ended));
    drop(shown);
    assert_eq!(program.ends(), 1, "asked once");
}

#[test]
fn a_closing_project_ends_its_agents_alone() {
    let agents = Agents::default();
    let (_one, first) = start(&agents, 1, 1);
    let (_two, second) = start(&agents, 2, 2);
    let names: Vec<String> = agents.seats().into_iter().map(|seat| seat.name).collect();
    assert_eq!(names, ["Claude", "Claude 2"]);
    agents.set_phase(TileId(1), Phase::Working);
    assert_eq!(agents.working(None).len(), 1);
    assert_eq!(agents.working(Some(SessionId(2))), []);
    agents.end_session(SessionId(1));
    assert_eq!((first.ends(), second.ends()), (1, 0));
}

#[test]
fn a_bounded_number_runs() {
    let agents = Agents::default();
    let tiles = 0..u64::try_from(AGENTS_MAX).expect("small");
    let _shown: Vec<_> = tiles.map(|tile| start(&agents, tile, 1)).collect();
    let seat = agents.seats().into_iter().next().map(|seat| sw_agent::Seat { tile: TileId(99), ..seat });
    assert!(agents.sit(seat.expect("some run"), token(99)).is_err());
}
