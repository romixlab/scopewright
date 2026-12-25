//! The tiles as `layouts.tiles.get` lists them: each node after the one it is in.

use crate::{Desk, Tiling, Who};
use sw_api_types::TileNumber;
use sw_layouts::tiles::{Axis, Node, Spot, WindowNumber};
use sw_layouts_api::{TILE_NODES_MAX, TILE_PAGE_MAX, TileNodeIsOwned, TileNodeOwned, TilePlaceOwned, TileWindowOwned};
use sw_session_host::calls::cut;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Index, Percent};

/// The desks that `who` sees, at most [TILE_NODES_MAX] nodes.
pub fn list(tiling: &Tiling, who: Who) -> MaxLen<Vec<TileNodeOwned>, TILE_NODES_MAX> {
    let mut listing = Listing { tiling, who, nodes: Vec::new() };
    for desk in tiling.desks().filter(|desk| who.sees_desk(&desk.key)) {
        listing.desk(desk);
    }
    MaxLen::new(listing.nodes).expect("cut to TILE_NODES_MAX")
}

/// The list `get` answers, as it grows.
struct Listing<'a> {
    tiling: &'a Tiling,
    who: Who,
    nodes: Vec<TileNodeOwned>,
}

/// The place of a node in the list.
type At = Index<Item, u16>;

const WHOLE: Percent<u8> = Percent::new(100);

impl Listing<'_> {
    /// Adds a node, which is in `within`; `None` past the limit.
    fn add(&mut self, within: Option<At>, share: Percent<u8>, is: TileNodeIsOwned) -> Option<At> {
        if self.nodes.len() >= TILE_NODES_MAX {
            return None;
        }
        let at = u16::try_from(self.nodes.len()).expect("TILE_NODES_MAX fits u16");
        self.nodes.push(TileNodeOwned { within, share, is });
        Some(Index::new(at))
    }

    fn desk(&mut self, desk: &Desk) {
        let spots = desk.tiles.spots();
        for window in &desk.tiles.windows {
            let is = TileNodeIsOwned::Window(TileWindowOwned {
                project: desk.key.session,
                page: MaxLen::new(cut(&desk.key.page, TILE_PAGE_MAX).to_owned()).expect("cut to TILE_PAGE_MAX"),
                is_popped_out: window.number != WindowNumber::MAIN,
                is_shown: desk.is_shown,
            });
            let within = self.add(None, WHOLE, is);
            if let Some(root) = &window.root {
                self.node((root, WHOLE), within, &spots);
            }
            for tile in window.alone.iter().chain(&window.floating) {
                self.tile(*tile, within, spots.get(tile));
            }
        }
    }

    fn node(&mut self, (node, share): (&Node, Percent<u8>), within: Option<At>, spots: &std::collections::BTreeMap<TileNumber, Spot>) {
        match node {
            Node::Split { axis, parts } => {
                let is = match axis {
                    Axis::Row => TileNodeIsOwned::Row,
                    Axis::Column => TileNodeIsOwned::Column,
                };
                let within = self.add(within, share, is);
                for (part, share) in parts.iter().zip(sw_layouts::tiles::shares(parts)) {
                    self.node((&part.node, share), within, spots);
                }
            }
            Node::Tabs { tabs, .. } => {
                let within = self.add(within, share, TileNodeIsOwned::Tabs);
                for tile in tabs {
                    self.tile(*tile, within, spots.get(tile));
                }
            }
        }
    }

    /// Adds `tile`, unless its window has not told it yet.
    fn tile(&mut self, tile: TileNumber, within: Option<At>, spot: Option<&Spot>) {
        let Some(here) = self.tiling.tile(tile) else { return };
        let is = TileNodeIsOwned::Tile(TilePlaceOwned {
            tile,
            widget: here.widget.clone(),
            title: MaxLen::new(here.seen.short_title().to_owned()).expect("cut to TILE_TITLE_MAX"),
            size: here.size,
            is_front: spot.is_some_and(|spot| spot.is_front),
            is_floating: spot.is_some_and(|spot| spot.area.is_none()),
            is_private: !self.who.viewer.sees(&here.seen),
        });
        self.add(within, WHOLE, is);
    }
}
