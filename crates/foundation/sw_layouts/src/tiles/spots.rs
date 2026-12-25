//! Where each tile of a desk is and what a change does to it: which tiles move, and which lose their room.

use super::{Axis, Node, TileWindow, Tiles, WindowNumber, sum};
use std::collections::BTreeMap;
use sw_api_types::TileNumber;

/// The least of its area a tile keeps before it counts as covered.
const COVERED: f32 = 0.5;

/// How far an edge moves before the tile counts as moved, as a part of its window.
const MOVED: f32 = 0.002;

/// Where a tile is in its window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// The window.
    pub window: WindowNumber,
    /// Its left, top, width and height as parts of the window; none for a tile that floats.
    pub area: Option<[f32; 4]>,
    /// Whether it is in front of the other tabs.
    pub is_front: bool,
}

/// What a change takes from a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Harm {
    /// It is closed.
    Closed,
    /// It goes to another window.
    Elsewhere,
    /// It goes behind another tab.
    Hidden,
    /// It has less than half of its room left.
    Shrunk,
}

impl Spot {
    fn size(&self) -> f32 {
        self.area.map_or(1.0, |[_, _, width, height]| width * height)
    }
}

impl Tiles {
    /// Where each tile is.
    pub fn spots(&self) -> BTreeMap<TileNumber, Spot> {
        let mut spots = BTreeMap::new();
        for TileWindow { number: window, root, alone, floating } in &self.windows {
            let whole = [0.0, 0.0, 1.0, 1.0];
            if let Some(root) = root {
                note(root, (*window, whole), &mut spots);
            }
            spots.extend(alone.map(|tile| (tile, Spot { window: *window, area: Some(whole), is_front: true })));
            let over = floating.iter().map(|tile| (*tile, Spot { window: *window, area: None, is_front: true }));
            spots.extend(over);
        }
        spots
    }

    /// What it would take from `tile` to become `after`.
    pub fn harm(&self, after: &Self, tile: TileNumber) -> Option<Harm> {
        let was = *self.spots().get(&tile)?;
        let Some(is) = after.spots().get(&tile).copied() else {
            return Some(Harm::Closed);
        };
        if is.window != was.window {
            return Some(Harm::Elsewhere);
        }
        if !was.is_front {
            return None;
        }
        if !is.is_front {
            return Some(Harm::Hidden);
        }
        (is.size() < was.size() * COVERED).then_some(Harm::Shrunk)
    }

    /// Whether `tile` is not where it was once this becomes `after`.
    pub fn moves(&self, after: &Self, tile: TileNumber) -> bool {
        match (self.spots().get(&tile), after.spots().get(&tile)) {
            (Some(was), Some(is)) => {
                let edges = was.area.zip(is.area);
                let stays = edges.map_or(was.area.is_none() && is.area.is_none(), |(was, is)| {
                    was.iter().zip(is).all(|(was, is)| (was - is).abs() < MOVED)
                });
                !stays || was.window != is.window || was.is_front != is.is_front
            }
            (was, is) => was.is_some() || is.is_some(),
        }
    }
}

/// Notes where the tiles of `node` are, which fills `area` of `window`.
fn note(node: &Node, (window, area): (WindowNumber, [f32; 4]), spots: &mut BTreeMap<TileNumber, Spot>) {
    match node {
        Node::Tabs { tabs, front } => {
            let spot = |tile| Spot { window, area: Some(area), is_front: *front == Some(tile) };
            spots.extend(tabs.iter().map(|tile| (*tile, spot(*tile))));
        }
        Node::Split { axis, parts } => {
            let [mut left, mut top, width, height] = area;
            let all = sum(parts);
            for part in parts {
                let share = part.weight / all;
                match axis {
                    Axis::Row => {
                        note(&part.node, (window, [left, top, width * share, height]), spots);
                        left += width * share;
                    }
                    Axis::Column => {
                        note(&part.node, (window, [left, top, width, height * share]), spots);
                        top += height * share;
                    }
                }
            }
        }
    }
}
