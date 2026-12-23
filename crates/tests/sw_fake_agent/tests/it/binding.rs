//! The token binds the agent of a tile to the tile and its project (AI-27).

use crate::{Bench, until};
use ve_pty::End;

#[test]
fn an_agent_in_a_tile_joins_under_its_tiles_name() {
    let bench = Bench::new();
    let fake = bench.agent("Claude 2");
    until("the agent's answer", || fake.running.text().contains("ready").then_some(()));
    let text = fake.running.text();
    assert!(text.contains("Fake agent 1.0"), "its screen: {text}");
    assert!(text.contains("Claude 2"), "the session names it after its tile: {text}");
    assert_eq!(bench.commands.agents().seats().len(), 1, "it sits in its tile");
    assert_eq!(fake.session, bench.commands.focused());

    bench.commands.agents().tell(fake.tile, "sw:1 the dip").expect("it takes a line");
    fake.running.pty.send(b"\rquit 3\r").expect("it runs");
    assert_eq!(until("its end", || fake.running.end_of()), End::Code(3));
    assert!(fake.running.text().contains("got sw:1 the dip"), "{}", fake.running.text());
    until("its actor leaves", || (bench.actors().len() == 1).then_some(()));
    drop(fake.shown);
}
