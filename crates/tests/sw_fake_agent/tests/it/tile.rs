//! The tile from its presets to its program's end (AI-25, AI-26).

use crate::{Bench, FAKE, until};
use egui_kittest::kittest::Queryable as _;

#[test]
fn a_typed_command_runs_in_the_tile_and_says_how_it_ended() {
    let bench = Bench::new();
    let mut h = bench.tile();
    h.get_by_label("Command line").focus();
    h.run_steps(2);
    h.get_by_label("Command line").type_text(FAKE);
    h.run_steps(2);
    h.get_by_label("Command").click();
    h.run_steps(4);
    assert!(h.query_by_label("Terminal").is_some(), "the terminal took the presets' place");
    assert_eq!(bench.commands.agents().seats().len(), 1, "it sits in the session's table");

    let tile = bench.commands.agents().seats().first().expect("it sits there").tile;
    bench.commands.agents().tell(tile, "quit 3").expect("it takes a line");
    h.get_by_label("Terminal").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    until("the end in the tile", || {
        h.step();
        h.query_by_label_contains("ended with exit code 3").map(drop)
    });
    assert!(h.query_by_label("Start again").is_some());
}
