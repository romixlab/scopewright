//! Boards and their picture files, read as a person or an agent gives them.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod corpus;
mod fuzzed;
mod naming;
mod picture;
mod refused;

/// A made-up board, 40 by 20 mm: a header, a plug at the left edge, a chip, a resistor, a test point, a part on the back
/// and a mounting hole.
const BOARD: &str = include_str!("relay.board.toml");
/// Its picture file: seen from the front, not turned.
const NAMES: &str = include_str!("relay.picture.toml");

/// The picture of the made-up board.
fn relay() -> sw_pcb::Picture {
    sw_pcb::read(BOARD, Some(NAMES)).expect("the made-up board")
}
