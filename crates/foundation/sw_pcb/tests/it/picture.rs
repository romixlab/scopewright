//! What is drawn of a board: places, outlines, small parts and holes.

use crate::{BOARD, relay};
use sw_pcb::{Area, Kind, Mm, Point, read};

fn is_near(a: Point, (x, y): (f32, f32)) -> bool {
    (a.x - x).abs() < 0.01 && (a.y - y).abs() < 0.01
}

fn is_box(area: Area, min: (f32, f32), max: (f32, f32)) -> bool {
    is_near(area.min, min) && is_near(area.max, max)
}

#[test]
fn the_edge_and_what_is_cut_out() {
    let board = relay();
    assert_eq!(board.outline.len(), 16, "4 corners and an arc of 12 pieces: {:?}", board.outline);
    assert!(board.outline.iter().all(|p| p.x >= -0.001 && p.y >= -0.001 && p.x <= 40.0 && p.y <= 20.0));
    assert_eq!(board.cutouts.len(), 1);
    assert_eq!(board.holes.len(), 1);
    assert_eq!(board.holes[0].diameter, Mm(3.2));
    assert!(is_near(board.holes[0].at, (36.0, 4.0)));
}

#[test]
fn a_mounting_hole_a_net_tie_and_a_hidden_part_are_no_boxes() {
    // of the parts without a name only the resistor is left: it stands upright
    let board = relay();
    assert_eq!(board.small.len(), 1, "{:?}", board.small);
    assert!(is_box(board.small[0], (25.6, 9.2), (26.4, 10.8)), "{:?}", board.small);
}

#[test]
fn a_header_of_two_rows_is_turned_with_its_part() {
    let board = relay();
    let header = board.part("J1").expect("the header");
    assert_eq!(header.kind, Kind::Header);
    let middle = |number| header.pin(number).expect("a pin").pads[0].middle();
    assert!(is_near(middle("1"), (10.0, 5.0)));
    assert!(is_near(middle("2"), (10.0, 2.46)), "to the right of 1 before the turn, above it after");
    assert!(is_near(middle("3"), (12.54, 5.0)));
    assert!(is_box(header.body, (9.0, 1.0), (14.0, 6.0)), "{:?}", header.body);
    assert!(header.outline.is_empty(), "its box is its outline");
    assert_eq!(header.lines.len(), 1);
}

#[test]
fn a_plug_keeps_its_outline_and_reaches_past_the_edge() {
    let board = relay();
    let plug = board.part("J2").expect("the plug");
    assert_eq!(plug.kind, Kind::Plug);
    assert_eq!(plug.outline.len(), 8);
    assert!(is_near(plug.body.min, (-3.0, 9.0)));
    assert_eq!(plug.lines.len(), 3);
    let shell = plug.pin("S").expect("the shell");
    assert_eq!(shell.pads.len(), 2, "two pads of one number are one pin");
    assert!(is_box(shell.pads[0], (-0.5, 8.5), (0.5, 10.5)), "{:?}", shell.pads);
    assert_eq!(plug.pins.len(), 3, "a pad without a number is no pin");
}

#[test]
fn a_chip_may_have_pads() {
    let board = relay();
    let chip = board.part("U1").expect("the chip");
    assert_eq!(chip.kind, Kind::Chip);
    assert_eq!(chip.pins.len(), 2);
}

#[test]
fn a_part_that_stands_askew_has_an_outline() {
    let askew = BOARD.replace("at = [20.0, 10.0]", "at = [20.0, 10.0]\nrotation = 45.0");
    let board = read(&askew, Some(crate::NAMES)).expect("a board");
    let chip = board.part("U1").expect("the chip");
    assert_eq!(chip.outline.len(), 4);
    assert!((chip.body.width().0 - 3.0 * 2.0_f32.sqrt()).abs() < 0.01, "{:?}", chip.body);
}

#[test]
fn a_board_is_turned() {
    let names = crate::NAMES.replace("hide =", "turn = 270\nhide =");
    let board = read(BOARD, Some(&names)).expect("a board");
    // three quarters clockwise: what was at the right is above
    assert!(is_near(board.holes[0].at, (4.0, 4.0)), "{:?}", board.holes);
    let plug = board.part("J2").expect("the plug");
    assert!(plug.body.max.y > 42.9, "the plug reaches past the lower edge: {:?}", plug.body);
}

#[test]
fn the_back_is_seen_from_the_back() {
    let board = read(BOARD, Some("format = 1\nname = \"Relay board\"\nside = \"back\"")).expect("a board");
    assert!(board.parts.is_empty());
    assert_eq!(board.small.len(), 1, "the parts of the front are not seen");
    assert!(is_near(board.small[0].middle(), (10.0, 10.0)), "{:?}", board.small);
    assert!(is_near(board.holes[0].at, (4.0, 4.0)));
}

#[test]
fn a_board_without_a_picture_file_shows_its_connectors() {
    let board = read(BOARD, None).expect("a board");
    assert_eq!(board.name, "relay");
    let names: Vec<_> = board.parts.iter().map(|part| (part.reference.as_str(), part.about.as_str())).collect();
    assert_eq!(names, [("J1", "Header 2x2"), ("J2", "Plug")]);
    assert_eq!(board.small.len(), 3, "the chip, the resistor and the test point");
}

#[test]
fn a_board_without_nets_and_details_is_a_plain_picture() {
    let plain = "format = 1\nboard = \"a/b.kicad_pcb\"\n[outline]\nstart = [0, 0]\n\
        edges = [{ to = [9, 0] }, { to = [9, 9] }, { to = [0, 9] }, { to = [0, 0] }]\n\
        [[footprint]]\nref = \"J1\"\nat = [3, 3]\nbody = [[-1, -1], [1, 1]]\nconnector = true\n";
    let board = read(plain, None).expect("a board");
    assert_eq!(board.name, "b");
    let part = board.part("J1").expect("the connector");
    assert!(part.outline.is_empty() && part.lines.is_empty() && part.pins.is_empty());
}
