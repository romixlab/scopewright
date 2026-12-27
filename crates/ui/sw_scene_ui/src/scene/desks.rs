//! A desk of the shell as the values the commands arrange (PLAT-9), and back: the shell names a tile by its slot on the
//! desk, everybody else by a number that no other tile of the app has.

use egui::Vec2;
use sw_api::sw_api_types::{SessionId, TileNumber};
use sw_api::sw_layouts_api::TileSize;
use sw_commands::{Desk, DeskKey, HandsOn};
use sw_layouts::tiles::{Axis, Node, Part, TileWindow, Tiles, WindowNumber};
use ve_app::prelude::Widget;
use ve_app::{Grid, Hands, Shell, SlotId, TileKey, ViewportSlot};

/// The key of the project `widget` shows whichever desk it is on; `None` for one that shows none or the one in front.
pub fn project_of(widget: &dyn Widget) -> Option<String> {
    let owner = widget.owner().filter(|_| !sw_timeline_ui::is_timeline(widget));
    owner.map(|owner| owner.key)
}

/// The session whose desk has the key `owner`; `None` for the desk of no project.
pub fn session_of(owner: &str) -> Option<SessionId> {
    let id = owner.rsplit(' ').next()?.parse().ok().map(SessionId)?;
    (id.to_string() == owner).then_some(id)
}

/// A desk as its window's shell has it.
#[derive(Clone)]
pub(super) struct DeskHere {
    key: DeskKey,
    is_shown: bool,
    /// The desk as every [TileKey] of it names it, by one of them; `None` without a tile.
    of: Option<TileKey>,
    grids: Vec<Grid>,
    hands: Hands,
}

impl DeskHere {
    /// The desks of the projects that `shell` holds.
    pub(super) fn all(shell: &Shell) -> Vec<Self> {
        let of = |(owner, page): (&str, &str)| {
            let key = DeskKey { session: session_of(owner)?, page: page.to_owned() };
            Some(Self {
                key,
                is_shown: shell.owner() == owner && shell.page() == page,
                of: shell.tile(owner, page, SlotId(0)),
                grids: shell.grids(owner, page),
                hands: shell.hands(owner, page),
            })
        };
        shell.desks().filter_map(of).collect()
    }

    pub(super) fn is(&self, key: &DeskKey) -> bool {
        self.key == *key
    }

    pub(super) fn key(&self) -> &DeskKey {
        &self.key
    }

    fn tile(&self, slot: SlotId) -> Option<TileKey> {
        self.of.map(|of| TileKey { slot, ..of })
    }

    /// The tiles on it.
    pub(super) fn tiles(&self) -> impl Iterator<Item = TileKey> {
        let slots = |grid: &Grid| {
            let docked = grid.root.iter().flat_map(ve_app::Node::slots);
            docked.chain(grid.alone).chain(grid.floating.iter().copied()).collect::<Vec<_>>()
        };
        self.grids.iter().flat_map(slots).filter_map(|slot| self.tile(slot))
    }

    /// How large `tile` was drawn last.
    pub(super) fn size(&self, tile: TileKey) -> Option<TileSize> {
        self.grids.iter().find_map(|grid| {
            let size = grid.sizes.get(&tile.slot)?;
            (self.tile(tile.slot) == Some(tile)).then(|| in_points(*size))
        })
    }

    /// It for the commands, its tiles numbered by `number`.
    pub(super) fn told(&self, number: impl Fn(TileKey) -> Option<TileNumber>) -> Desk {
        let numbered = |slot| number(self.tile(slot)?);
        Desk {
            key: self.key.clone(),
            is_shown: self.is_shown,
            tiles: tiles_of(&self.grids, &numbered),
            hands: HandsOn {
                is_dragging: self.hands.is_holding,
                typing: self.hands.typing.and_then(numbered),
            },
        }
    }
}

/// `size` in whole points.
pub(super) fn in_points(size: Vec2) -> TileSize {
    TileSize { width: size.x.round() as u16, height: size.y.round() as u16 }
}

/// The windows `grids` with their tiles numbered by `number`; one without a number stays out.
fn tiles_of(grids: &[Grid], number: &impl Fn(SlotId) -> Option<TileNumber>) -> Tiles {
    let window = |grid: &Grid| TileWindow {
        number: WindowNumber(grid.window.0),
        root: grid.root.as_ref().and_then(|root| node_of(root, number)),
        alone: grid.alone.and_then(number),
        floating: grid.floating.iter().copied().filter_map(number).collect(),
    };
    Tiles { windows: grids.iter().map(window).collect() }
}

fn node_of(node: &ve_app::Node, number: &impl Fn(SlotId) -> Option<TileNumber>) -> Option<Node> {
    let split = |axis, parts: &[(f32, ve_app::Node)]| {
        let parts = parts
            .iter()
            .filter_map(|(weight, node)| Some(Part { weight: *weight, node: node_of(node, number)? }));
        let mut parts: Vec<Part> = parts.collect();
        match parts.len() {
            0 | 1 => parts.pop().map(|part| part.node),
            _ => Some(Node::Split { axis, parts }),
        }
    };
    match node {
        ve_app::Node::Horizontal(parts) => split(Axis::Row, parts),
        ve_app::Node::Vertical(parts) => split(Axis::Column, parts),
        ve_app::Node::Tabs { tabs, active } => {
            let tabs: Vec<TileNumber> = tabs.iter().copied().filter_map(number).collect();
            (!tabs.is_empty()).then(|| Node::Tabs { tabs, front: active.and_then(number) })
        }
    }
}

/// The windows of `tiles` for the shell, which knows a tile by the slot `slot` gives; one closed meanwhile has none.
pub(super) fn grids_of(tiles: &Tiles, slot: &impl Fn(TileNumber) -> Option<SlotId>) -> Vec<Grid> {
    let window = |window: &TileWindow| Grid {
        window: ViewportSlot(window.number.0),
        root: window.root.as_ref().map(|root| shell_node(root, slot)),
        alone: window.alone.and_then(slot),
        floating: window.floating.iter().copied().filter_map(slot).collect(),
        ..Grid::default()
    };
    tiles.windows.iter().map(window).collect()
}

fn shell_node(node: &Node, slot: &impl Fn(TileNumber) -> Option<SlotId>) -> ve_app::Node {
    match node {
        Node::Split { axis, parts } => {
            let parts = parts.iter().map(|part| (part.weight, shell_node(&part.node, slot))).collect();
            match axis {
                Axis::Row => ve_app::Node::Horizontal(parts),
                Axis::Column => ve_app::Node::Vertical(parts),
            }
        }
        Node::Tabs { tabs, front } => ve_app::Node::Tabs {
            tabs: tabs.iter().copied().filter_map(slot).collect(),
            active: front.and_then(slot),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(slots: &[u64]) -> ve_app::Node {
        let tabs: Vec<SlotId> = slots.iter().map(|slot| SlotId(*slot)).collect();
        ve_app::Node::Tabs { active: tabs.first().copied(), tabs }
    }

    #[test]
    fn a_desks_key_leads_back_to_its_session() {
        assert_eq!(session_of(&SessionId(12).to_string()), Some(SessionId(12)));
        assert_eq!(session_of(""), None, "the desk of no project");
        assert_eq!(session_of("12"), None);
    }

    #[test]
    fn a_desk_comes_back_as_it_was() {
        let column = ve_app::Node::Vertical(vec![(3.0, tabs(&[1, 2])), (1.0, tabs(&[3]))]);
        let main = ve_app::Node::Horizontal(vec![(2.0, column), (1.0, tabs(&[4]))]);
        let grids = vec![
            Grid { root: Some(main), floating: vec![SlotId(5)], ..Grid::default() },
            Grid {
                window: ViewportSlot(2),
                alone: Some(SlotId(6)),
                ..Grid::default()
            },
        ];
        let numbered = |slot: SlotId| u32::try_from(slot.0 + 10).ok().map(TileNumber);
        let tiles = tiles_of(&grids, &numbered);
        let all: Vec<u32> = tiles.all().iter().map(|tile| tile.0).collect();
        assert_eq!(all, [11, 12, 13, 14, 15, 16]);
        assert_eq!(grids_of(&tiles, &|tile| Some(SlotId(u64::from(tile.0 - 10)))), grids);
    }

    #[test]
    fn a_tile_without_a_number_leaves_its_room() {
        let main = ve_app::Node::Horizontal(vec![(2.0, tabs(&[1])), (1.0, tabs(&[2]))]);
        let grids = [Grid { root: Some(main), ..Grid::default() }];
        let tiles = tiles_of(&grids, &|slot| (slot.0 == 1).then_some(TileNumber(1)));
        assert_eq!(tiles.windows[0].root, Some(Node::one(TileNumber(1))));
    }
}
