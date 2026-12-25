//! The steps of an arrangement on a desk of a timeline (1), a table and a histogram on tabs under it (2, 3), and an
//! agent's terminal beside both (4).

use super::*;
use ww_api::prelude::MaxLen;
const fn tile(number: u32) -> TileNumber {
    TileNumber(number)
}

fn shares_of(shares: &[(u32, u8)]) -> TileStepOwned {
    let shares = shares.iter().map(|(number, share)| TileShare { tile: tile(*number), share: Percent::new(*share) });
    let shares: Vec<_> = shares.collect();
    TileStepOwned::Shares { shares: MaxLen::new(shares).expect("a few") }
}

fn tabs(tiles: &[u32], front: u32) -> Node {
    Node::Tabs {
        tabs: tiles.iter().copied().map(TileNumber).collect(),
        front: Some(tile(front)),
    }
}

fn split(axis: Axis, parts: Vec<(f32, Node)>) -> Node {
    let parts = parts.into_iter().map(|(weight, node)| Part { weight, node }).collect();
    Node::Split { axis, parts }
}

fn main_window(root: Node) -> Tiles {
    Tiles {
        windows: vec![TileWindow { root: Some(root), ..TileWindow::empty(WindowNumber::MAIN) }],
    }
}

fn desk() -> Tiles {
    let left = split(Axis::Column, vec![(3.0, tabs(&[1], 1)), (1.0, tabs(&[2, 3], 2))]);
    main_window(split(Axis::Row, vec![(3.0, left), (1.0, tabs(&[4], 4))]))
}

fn moved(tile: u32, place: WidgetPlace, at: u32, share: Option<u8>) -> TileStepOwned {
    TileStepOwned::Move {
        tile: TileNumber(tile),
        place,
        at: TileNumber(at),
        share: share.map(Percent::new),
    }
}

fn after(steps: &[TileStepOwned]) -> Tiles {
    let mut tiles = desk();
    tiles.arrange(steps, &mut None).expect("steps that can be done");
    tiles
}

fn refused(steps: &[TileStepOwned]) -> TilesError {
    desk().arrange(steps, &mut None).expect_err("a step that cannot be done")
}

/// The width and height of a tile in percent of its window.
fn size(tiles: &Tiles, number: u32) -> (u8, u8) {
    let [_, _, width, height] = tiles.spots()[&tile(number)].area.expect("docked");
    ((width * 100.0).round() as u8, (height * 100.0).round() as u8)
}

#[test]
fn a_tile_goes_to_each_side_of_another() {
    let right = after(&[moved(4, WidgetPlace::Beside, 1, Some(25))]);
    let top = split(Axis::Row, vec![(0.75, tabs(&[1], 1)), (0.25, tabs(&[4], 4))]);
    let wanted = main_window(split(Axis::Column, vec![(3.0, top), (1.0, tabs(&[2, 3], 2))]));
    assert!(right.is_like(&wanted), "the row left with one part is gone: {right:?}");

    let above = after(&[moved(4, WidgetPlace::Above, 1, None)]);
    assert_eq!(size(&above, 4), (100, 38), "a third part of the same split, half the room of the timeline");
    assert_eq!(above.all(), [4, 1, 2, 3].map(tile));
    let left = after(&[moved(3, WidgetPlace::Left, 4, Some(40))]);
    assert_eq!(left.all(), [1, 2, 3, 4].map(tile));
    assert_eq!(size(&left, 3), (10, 100));
}

#[test]
fn a_tile_goes_into_the_tabs_of_another_in_front() {
    let tabbed = after(&[moved(1, WidgetPlace::Tab, 4, None)]);
    assert!(tabbed.is_like(&main_window(split(Axis::Row, vec![(3.0, tabs(&[2, 3], 2)), (1.0, tabs(&[4, 1], 1))]))));
}

#[test]
fn a_tile_goes_to_no_place_that_takes_none() {
    assert_eq!(refused(&[moved(1, WidgetPlace::Tab, 1, None)]), TilesError::TakesNoOther);
    assert_eq!(refused(&[moved(1, WidgetPlace::Tab, 9, None)]), TilesError::UnknownTile);
    assert_eq!(refused(&[moved(9, WidgetPlace::Below, 1, Some(2))]), TilesError::BadShares);
    let onto_a_window = [TileStepOwned::PopOut(tile(4)), moved(1, WidgetPlace::Below, 4, None)];
    assert_eq!(refused(&onto_a_window), TilesError::TakesNoOther);
}

#[test]
fn shares_go_to_the_split_that_holds_the_tiles_apart() {
    let wide = after(&[shares_of(&[(2, 40), (4, 60)])]);
    assert_eq!((size(&wide, 1), size(&wide, 4)), ((40, 75), (60, 100)), "the row, by a tile of each part");
    let one = after(&[shares_of(&[(1, 50)])]);
    assert_eq!(size(&one, 1), (75, 50), "the nearest split: the column");
    let own = after(&[shares_of(&[(4, 50)])]);
    assert_eq!((size(&own, 4), size(&own, 1)), ((50, 100), (50, 75)), "the others share the rest");
}

#[test]
fn shares_that_do_not_fit_are_refused() {
    for shares in [
        &[(2, 50), (3, 50)][..],
        &[(1, 50), (2, 30), (4, 20)],
        &[(1, 97)],
        &[(1, 80), (2, 80)],
        &[(1, 30), (2, 30)],
        &[],
    ] {
        assert_eq!(refused(&[shares_of(shares)]), TilesError::BadShares, "{shares:?}");
    }
    assert_eq!(refused(&[shares_of(&[(9, 50)])]), TilesError::UnknownTile);
}

#[test]
fn an_enlarged_tile_goes_back_to_its_place() {
    let (mut tiles, mut enlarged) = (desk(), None);
    tiles.arrange(&[TileStepOwned::Enlarge(tile(3))], &mut enlarged).expect("a tile");
    assert_eq!(size(&tiles, 3), (80, 80));
    assert!(tiles.spots()[&tile(3)].is_front);
    tiles.arrange(&[TileStepOwned::PutBack], &mut enlarged).expect("it was enlarged");
    assert_eq!((tiles, enlarged), (desk(), None));
    assert_eq!(refused(&[TileStepOwned::PutBack]), TilesError::Nothing);
    assert_eq!(after(&[TileStepOwned::Enlarge(tile(1)), TileStepOwned::PutBack]), desk(), "in one call");
}

#[test]
fn a_popped_out_tile_comes_back_by_a_move() {
    let mut tiles = after(&[TileStepOwned::PopOut(tile(4))]);
    assert_eq!(tiles.windows[1], TileWindow { alone: Some(tile(4)), ..TileWindow::empty(WindowNumber(1)) });
    assert_eq!(desk().harm(&tiles, tile(4)), Some(Harm::Elsewhere));
    tiles.arrange(&[moved(4, WidgetPlace::Below, 2, None)], &mut None).expect("a tile");
    assert_eq!(tiles.windows.len(), 1, "its window is gone");
}

#[test]
fn what_a_change_takes_from_a_tile_is_told() {
    let harm = |steps: &[TileStepOwned], number| desk().harm(&after(steps), tile(number));
    assert_eq!(harm(&[TileStepOwned::Front(tile(3))], 2), Some(Harm::Hidden));
    assert_eq!(harm(&[TileStepOwned::Front(tile(3))], 1), None);
    assert_eq!(harm(&[TileStepOwned::Enlarge(tile(2))], 4), None, "25 % to 20 %: narrower, not covered");
    assert_eq!(harm(&[TileStepOwned::Enlarge(tile(2))], 1), Some(Harm::Shrunk));
    assert_eq!(harm(&[moved(1, WidgetPlace::Tab, 4, None)], 4), Some(Harm::Hidden));
    let mut closed = desk();
    closed.take_out(tile(4));
    assert_eq!(desk().harm(&closed, tile(4)), Some(Harm::Closed));
}

#[test]
fn a_tile_that_keeps_its_place_does_not_move() {
    let shares = after(&[shares_of(&[(1, 50)])]);
    assert!(desk().moves(&shares, tile(1)));
    assert!(!desk().moves(&shares, tile(4)));
}

#[test]
fn an_undo_keeps_what_opened_and_leaves_out_what_closed() {
    let mut now = desk();
    now.take_out(tile(3));
    now.move_to(tile(7), &Goes { place: WidgetPlace::Below, at: tile(4), share: None })
        .expect("a new tile");
    let back = now.put_back(desk());
    let left = split(Axis::Column, vec![(3.0, tabs(&[1], 1)), (1.0, tabs(&[2], 2))]);
    assert_eq!(back, main_window(split(Axis::Row, vec![(3.0, left), (1.0, tabs(&[4, 7], 4))])));
}
