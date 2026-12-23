//! A lane or a stretch handed to the agent of a tile (AI-29).

use crate::{Bench, until};
use sw_agent::line_of;

#[test]
fn a_line_about_a_stretch_reaches_the_prompt_without_enter() {
    let bench = Bench::new();
    let fake = bench.agent("Claude");
    until("the agent's prompt", || fake.running.text().contains("ready").then_some(()));
    bench
        .commands
        .agents()
        .tell(fake.tile, &line_of("sw:14", "I2C1, 12.4 to 13.1 ms"))
        .expect("it takes a line");
    until("the echo", || fake.running.text().contains("[sw:14 I2C1, 12.4 to 13.1 ms]").then_some(()));
    assert!(!fake.running.text().contains("got "), "nothing was sent for the person");
}
