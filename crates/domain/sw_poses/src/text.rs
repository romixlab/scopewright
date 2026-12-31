//! The text of a pose set, in KDL 2.0: read strictly, and written so that it reads back as it was.
//!
//! A text may come from anyone. Its length and its blocks are limited before the parser sees it, since the parser calls itself for
//! each block in a block. A word nobody knows is an error with its line and column, so that a typing error is never passed over.

mod nodes;
mod read;
mod shown;
mod write;

pub use read::read;
pub use write::write;

use sw_poses_api::{TurnAxis, TurnDirection, TurnOrder, WorldUp};

/// The words for the directions of an orientation.
const DIRECTIONS: [(&str, TurnDirection); 2] = [
    ("body-to-world", TurnDirection::BodyToWorld),
    ("world-to-body", TurnDirection::WorldToBody),
];
/// The words for the worlds.
const WORLDS: [(&str, WorldUp); 2] = [("z-up", WorldUp::ZUp), ("z-down", WorldUp::ZDown)];
/// The letters of the axes.
const AXES: [(char, TurnAxis); 3] = [('x', TurnAxis::X), ('y', TurnAxis::Y), ('z', TurnAxis::Z)];

/// The order `word` names: `wxyz`, `xyzw`, or three axes after `fixed-` or `moving-`.
fn order_of(word: &str) -> Option<TurnOrder> {
    match word {
        "wxyz" => return Some(TurnOrder::Wxyz),
        "xyzw" => return Some(TurnOrder::Xyzw),
        _ => {}
    }
    if let Some(letters) = word.strip_prefix("fixed-") {
        let [first, second, third] = axes_of(letters)?;
        return Some(TurnOrder::Fixed { first, second, third });
    }
    let [first, second, third] = axes_of(word.strip_prefix("moving-")?)?;
    Some(TurnOrder::Moving { first, second, third })
}

/// The three axes `letters` name.
fn axes_of(letters: &str) -> Option<[TurnAxis; 3]> {
    let axis = |letter| AXES.iter().find(|(own, _)| *own == letter).map(|(_, axis)| *axis);
    <[TurnAxis; 3]>::try_from(letters.chars().map(axis).collect::<Option<Vec<_>>>()?).ok()
}

/// The word for `order`; `None` for one of a later version.
fn word_of(order: TurnOrder) -> Option<String> {
    let letters = |of: [TurnAxis; 3]| {
        let letter = |axis: TurnAxis| AXES.iter().find(|(_, own)| *own == axis).map(|(letter, _)| *letter);
        of.into_iter().map(letter).collect::<Option<String>>()
    };
    Some(match order {
        TurnOrder::Wxyz => "wxyz".to_owned(),
        TurnOrder::Xyzw => "xyzw".to_owned(),
        TurnOrder::Fixed { first, second, third } => format!("fixed-{}", letters([first, second, third])?),
        TurnOrder::Moving { first, second, third } => format!("moving-{}", letters([first, second, third])?),
        TurnOrder::Unknown(_) => return None,
    })
}
