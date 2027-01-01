//! Lays out a desk that is open as an arrangement says, and keeps each tile that the arrangement has as it is now: the same
//! widget, with its focus and what it does not save (PLAT-9). The rest closes, and what is new is added.

use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use sw_layouts::text::{frame_told, widget_told};
use sw_panels::tile::held;
use ve_app::{ArrangementError, Grid, Node, Shell, SlotId, ViewportSlot};

/// Most containers in each other that are read; a deeper page is laid out anew.
const DEPTH_MAX: u8 = 64;

/// The page has a form that no grid says: it is laid out anew.
struct Unfit;

/// A page as an arrangement says it.
struct Page<'v> {
    desk: &'v Map<String, Value>,
    /// What the shell saved of each tile, by its number.
    slots: BTreeMap<SlotId, &'v Value>,
}

/// What a page needs to become another.
struct Change<'v> {
    page: &'v str,
    wanted: Page<'v>,
    grids: Vec<Grid>,
    /// The open tile for each that is wanted and is there.
    stay: BTreeMap<SlotId, SlotId>,
    /// The open tiles that go.
    go: Vec<SlotId>,
}

/// The windows of a page, by their numbers.
struct Windows {
    grids: BTreeMap<u32, Grid>,
    /// The tiles that stand in the splits and tabs of each.
    docked: BTreeMap<u32, BTreeSet<SlotId>>,
}

impl<'v> Page<'v> {
    fn of(desk: &'v Value) -> Result<Self, Unfit> {
        let desk = desk.as_object().ok_or(Unfit)?;
        let slots = desk
            .get("widgets")
            .and_then(|widgets| widgets.get("slots"))
            .and_then(Value::as_array)
            .ok_or(Unfit)?;
        let numbered = |slot: &'v Value| Ok((SlotId(slot.get("id").and_then(Value::as_u64).ok_or(Unfit)?), slot));
        Ok(Self {
            desk,
            slots: slots.iter().map(numbered).collect::<Result<_, Unfit>>()?,
        })
    }

    /// The tiles of each window. Each tile of the page is in one of them.
    fn grids(&self) -> Result<Vec<Grid>, Unfit> {
        let Windows { mut grids, docked } = self.windows()?;
        for (window, docked) in docked {
            let root = self.root(window, &docked)?;
            if let Some(grid) = grids.get_mut(&window) {
                grid.root = root;
            }
        }
        Ok(grids.into_values().collect())
    }

    /// The windows, the main one among them, without the trees of the docked tiles.
    fn windows(&self) -> Result<Windows, Unfit> {
        let mut windows = Windows {
            grids: BTreeMap::from([(0, Grid::default())]),
            docked: BTreeMap::new(),
        };
        for (slot, saved) in &self.slots {
            let place = saved.get("frame").and_then(|frame| frame.get("placement"));
            let is = |flag: &str| place.and_then(|place| place.get(flag)).and_then(Value::as_bool) == Some(true);
            let window = place.and_then(|place| place.get("viewport")).and_then(Value::as_u64).unwrap_or(0);
            let window = u32::try_from(window).map_err(|_large| Unfit)?;
            let new = || Grid { window: ViewportSlot(window), ..Grid::default() };
            let grid = windows.grids.entry(window).or_insert_with(new);
            if is("alone") {
                grid.alone = Some(*slot);
            } else if is("floating") {
                grid.floating.push(*slot);
            } else {
                windows.docked.entry(window).or_default().insert(*slot);
            }
        }
        Ok(windows)
    }

    /// The tree of `window`, which holds all its `docked` tiles.
    fn root(&self, window: u32, docked: &BTreeSet<SlotId>) -> Result<Option<Node>, Unfit> {
        let tree = if window == 0 {
            self.desk.get("tree")
        } else {
            self.desk.get("extra").and_then(|extra| extra.get(window.to_string()))
        };
        let root = Tree::of(tree.ok_or(Unfit)?, docked)?.root()?;
        let placed: BTreeSet<SlotId> = root.iter().flat_map(Node::slots).collect();
        if placed == *docked { Ok(root) } else { Err(Unfit) }
    }

    /// An arrangement of the tile `slot` alone, in the main window; `version` is that of the arrangement it is from.
    fn only(&self, slot: SlotId, version: &Value, page: &str) -> Option<Value> {
        let mut saved = (*self.slots.get(&slot)?).clone();
        saved["frame"]["placement"] = json!({ "viewport": 0, "floating": false, "alone": false });
        let mut desk = Map::new();
        for field in ["title", "widgets", "tree"] {
            desk.insert(field.to_owned(), self.desk.get(field)?.clone());
        }
        let mut desk = Value::Object(desk);
        desk["widgets"]["slots"] = json!([saved]);
        desk["tree"]["root"] = json!(1);
        desk["tree"]["tiles"] = json!({ "next_tile_id": 2, "tiles": { "1": { "Pane": slot.0 } }, "invisible": [] });
        Some(json!({ "version": version, "desks": { "": { page: desk } } }))
    }
}

/// The tiles of a window as the shell saves them.
struct Tree<'v> {
    root: &'v Value,
    tiles: &'v Map<String, Value>,
    /// The tiles that stand in the window's splits and tabs.
    docked: &'v BTreeSet<SlotId>,
}

impl<'v> Tree<'v> {
    fn of(tree: &'v Value, docked: &'v BTreeSet<SlotId>) -> Result<Self, Unfit> {
        let tiles = tree.get("tiles").and_then(|tiles| tiles.get("tiles")).and_then(Value::as_object);
        Ok(Self {
            root: tree.get("root").ok_or(Unfit)?,
            tiles: tiles.ok_or(Unfit)?,
            docked,
        })
    }

    fn root(&self) -> Result<Option<Node>, Unfit> {
        if self.root.is_null() {
            Ok(None)
        } else {
            self.node(self.root, DEPTH_MAX)
        }
    }

    fn tile(&self, id: &Value) -> Result<&'v Value, Unfit> {
        self.tiles.get(&id.as_u64().ok_or(Unfit)?.to_string()).ok_or(Unfit)
    }

    /// The number of the pane `id`; `None` for a container.
    fn pane(&self, id: &Value) -> Result<Option<SlotId>, Unfit> {
        let pane = self.tile(id)?.get("Pane");
        pane.map(|slot| slot.as_u64().map(SlotId).ok_or(Unfit)).transpose()
    }

    /// The tile `id` with all in it; `None` for one without a tile of this window.
    fn node(&self, id: &Value, depth: u8) -> Result<Option<Node>, Unfit> {
        let depth = depth.checked_sub(1).ok_or(Unfit)?;
        if let Some(slot) = self.pane(id)? {
            let is_here = self.docked.contains(&slot);
            return Ok(is_here.then(|| Node::Tabs { tabs: vec![slot], active: Some(slot) }));
        }
        let container = self.tile(id)?.get("Container").ok_or(Unfit)?;
        if let Some(tabs) = container.get("Tabs") {
            return self.tabs(tabs);
        }
        self.split(container.get("Linear").ok_or(Unfit)?, depth)
    }

    /// The split `linear` with all in it, at most `depth` deep.
    fn split(&self, linear: &Value, depth: u8) -> Result<Option<Node>, Unfit> {
        let shares = linear.get("shares").and_then(|shares| shares.get("shares"));
        let mut parts = Vec::new();
        for part in children(linear)? {
            let Some(node) = self.node(part, depth)? else { continue };
            let share = shares.and_then(|shares| shares.get(part.to_string())).and_then(Value::as_f64);
            parts.push((share.map_or(1.0, |share| share as f32), node));
        }
        if parts.is_empty() {
            return Ok(None);
        }
        match linear.get("dir").and_then(Value::as_str) {
            Some("Horizontal") => Ok(Some(Node::Horizontal(parts))),
            Some("Vertical") => Ok(Some(Node::Vertical(parts))),
            _ => Err(Unfit),
        }
    }

    fn tabs(&self, tabs: &Value) -> Result<Option<Node>, Unfit> {
        let slot = |id: &Value| self.pane(id)?.ok_or(Unfit);
        let mut slots = children(tabs)?.iter().map(slot).collect::<Result<Vec<_>, Unfit>>()?;
        slots.retain(|slot| self.docked.contains(slot));
        let active = tabs.get("active").filter(|active| !active.is_null()).map(slot).transpose()?;
        Ok((!slots.is_empty()).then_some(Node::Tabs { tabs: slots, active }))
    }
}

fn children(container: &Value) -> Result<&Vec<Value>, Unfit> {
    container.get("children").and_then(Value::as_array).ok_or(Unfit)
}

/// Whether two tiles show the same in the same frame, wherever they stand.
fn is_same(one: &Value, other: &Value) -> bool {
    let frame = |slot: &Value| slot.get("frame").map(frame_told).unwrap_or_default();
    let widget = |slot: &'_ Value| slot.get("widget").map(|widget| widget_told(widget).clone());
    widget(one) == widget(other) && frame(one) == frame(other)
}

impl<'v> Change<'v> {
    fn of(page: &'v str, now: &'v Value, wanted: &'v Value) -> Result<Self, Unfit> {
        let (now, wanted) = (Page::of(now)?, Page::of(wanted)?);
        let mut free = now.slots;
        let mut stay = BTreeMap::new();
        // the tile of the same number first: of two that show the same each stays itself
        for (slot, saved) in &wanted.slots {
            if free.get(slot).is_some_and(|open| is_same(open, saved)) {
                free.remove(slot);
                stay.insert(*slot, *slot);
            }
        }
        // a tile built again has a new number, which a text written before does not know
        for (slot, saved) in &wanted.slots {
            if stay.contains_key(slot) {
                continue;
            }
            let same = free.iter().find(|(_, open)| is_same(open, saved)).map(|(open, _)| *open);
            if let Some(open) = same {
                free.remove(&open);
                stay.insert(*slot, open);
            }
        }
        Ok(Self {
            page,
            grids: wanted.grids()?,
            wanted,
            stay,
            go: free.into_keys().collect(),
        })
    }

    /// Where the tiles that go are held in memory; `None` while one is in a window that runs by itself.
    fn going(&self, shell: &Shell, owner: &str) -> Option<Vec<usize>> {
        let at = |slot: &SlotId| {
            let mut open = shell.open_widgets();
            open.find(|open| open.owner == owner && open.page == self.page && open.slot == *slot)
                .map(|open| held(open.widget))
        };
        self.go.iter().map(at).collect()
    }

    /// Adds the tiles that are new, and gives each its place.
    fn show(mut self, shell: &mut Shell, owner: &str, version: &Value) -> Result<(), ArrangementError> {
        let new: Vec<SlotId> = self.wanted.slots.keys().copied().filter(|slot| !self.stay.contains_key(slot)).collect();
        for slot in new {
            let Some(only) = self.wanted.only(slot, version, self.page) else {
                continue;
            };
            let before = numbers(shell, owner, self.page);
            shell.arrange_beside(owner, only)?;
            // none for a view that may be open once on a page, and is
            if let Some(added) = numbers(shell, owner, self.page).difference(&before).next() {
                self.stay.insert(slot, *added);
            }
        }
        let grids = self.grids.iter().map(|grid| seated(grid, &self.stay)).collect();
        if let Err(why) = shell.set_grids(owner, self.page, grids) {
            // nothing moved: each tile is open, as a tab
            logweaver_marks::warn!("a layout's tiles did not go to their places: {why}", why: str = &why);
        }
        Ok(())
    }
}

/// The numbers of the tiles open on `page`.
fn numbers(shell: &Shell, owner: &str, page: &str) -> BTreeSet<SlotId> {
    let here = shell.open_widgets().filter(|open| open.owner == owner && open.page == page);
    here.map(|open| open.slot).collect()
}

/// `grid` of the tiles that `open` names for its own.
fn seated(grid: &Grid, open: &BTreeMap<SlotId, SlotId>) -> Grid {
    Grid {
        window: grid.window,
        root: grid.root.as_ref().and_then(|root| renamed(root, open)),
        alone: grid.alone.and_then(|slot| open.get(&slot).copied()),
        floating: grid.floating.iter().filter_map(|slot| open.get(slot).copied()).collect(),
        sizes: BTreeMap::new(),
    }
}

fn renamed(node: &Node, open: &BTreeMap<SlotId, SlotId>) -> Option<Node> {
    let split = |parts: &[(f32, Node)]| -> Option<Vec<(f32, Node)>> {
        let parts: Vec<_> = parts.iter().filter_map(|(share, part)| Some((*share, renamed(part, open)?))).collect();
        (!parts.is_empty()).then_some(parts)
    };
    match node {
        Node::Horizontal(parts) => split(parts).map(Node::Horizontal),
        Node::Vertical(parts) => split(parts).map(Node::Vertical),
        Node::Tabs { tabs, active } => {
            let tabs: Vec<SlotId> = tabs.iter().filter_map(|slot| open.get(slot).copied()).collect();
            let active = active.and_then(|slot| open.get(&slot).copied());
            (!tabs.is_empty()).then_some(Node::Tabs { tabs, active })
        }
    }
}

/// The pages of `arrangement`, one owner's.
fn pages(arrangement: &Value) -> Option<&Map<String, Value>> {
    arrangement.get("desks")?.get("")?.as_object()
}

/// What the desk needs on each page to go from `now` to `kept`; `None` where it is to be laid out anew.
fn changes<'v>(now: &'v Value, kept: &'v Value) -> Option<Vec<Change<'v>>> {
    let (now, kept) = (pages(now)?, pages(kept)?);
    if !now.keys().eq(kept.keys()) {
        return None;
    }
    let change = |(page, wanted): (&'v String, &'v Value)| Change::of(page, now.get(page).ok_or(Unfit)?, wanted);
    kept.iter().map(change).collect::<Result<_, Unfit>>().ok()
}

/// Lays out the desk `owner`, which is as `now` says, as `kept` says. Whether it did: nothing changed where it did not, and
/// the desk is to be laid out anew.
///
/// # Errors
///
/// When a new tile cannot be added; some tiles are gone then.
pub(crate) fn lay_out(shell: &mut Shell, owner: &str, (now, kept): (&Value, &Value)) -> Result<bool, ArrangementError> {
    let Some(changes) = changes(now, kept) else { return Ok(false) };
    let going: Option<Vec<Vec<usize>>> = changes.iter().map(|change| change.going(shell, owner)).collect();
    let Some(going) = going else { return Ok(false) };
    let going: BTreeSet<usize> = going.into_iter().flatten().collect();
    if !going.is_empty() {
        shell.retain(move |widget, _| !going.contains(&held(widget)));
    }
    let version = kept.get("version").cloned().unwrap_or_default();
    for change in changes {
        change.show(shell, owner, &version)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(id: u64, kind: &str, zoom: u64) -> Value {
        let place = json!({ "viewport": 0, "floating": false, "alone": false });
        json!({ "id": id, "widget": { "type": kind, "zoom": zoom }, "frame": { "size": "Auto", "placement": place } })
    }

    /// The page `timeline` of the tiles `slots`, one over the other.
    fn desk(slots: &[Value]) -> Value {
        let mut tiles = Map::new();
        for (at, slot) in slots.iter().enumerate() {
            tiles.insert((at + 2).to_string(), json!({ "Pane": slot["id"] }));
        }
        let children: Vec<usize> = (2..slots.len() + 2).collect();
        let linear = json!({ "children": children, "dir": "Vertical", "shares": { "shares": { "2": 3.0 } } });
        tiles.insert("1".to_owned(), json!({ "Container": { "Linear": linear } }));
        let tree = json!({ "id": 1, "root": 1, "tiles": { "next_tile_id": 99, "tiles": tiles, "invisible": [] } });
        let desk = json!({ "title": "Timeline", "widgets": { "slots": slots, "next_id": 9, "scope": "s" }, "tree": tree });
        json!({ "version": [4, 7], "desks": { "": { "timeline": desk } } })
    }

    fn one(slot: u64) -> Node {
        Node::Tabs { tabs: vec![SlotId(slot)], active: Some(SlotId(slot)) }
    }

    #[test]
    fn a_tile_that_shows_the_same_stays_and_another_goes() {
        let now = desk(&[slot(1, "A", 1), slot(2, "B", 1), slot(7, "C", 1)]);
        let kept = desk(&[slot(2, "B", 2), slot(1, "A", 1), slot(3, "C", 1)]);
        let changes = changes(&now, &kept).expect("the same page");
        let [change] = changes.as_slice() else { panic!("one page") };
        let stay = BTreeMap::from([(SlotId(1), SlotId(1)), (SlotId(3), SlotId(7))]);
        assert_eq!(change.stay, stay, "C has a new number, and is the same tile");
        assert_eq!(change.go, [SlotId(2)], "B shows something else");
        let root = Node::Vertical(vec![(3.0, one(2)), (1.0, one(1)), (1.0, one(3))]);
        assert_eq!(change.grids, [Grid { root: Some(root), ..Grid::default() }]);
    }

    #[test]
    fn a_page_with_another_form_is_laid_out_anew() {
        let now = desk(&[slot(1, "A", 1)]);
        let mut grid = now.clone();
        grid["desks"][""]["timeline"]["tree"]["tiles"]["tiles"]["1"] = json!({ "Container": { "Grid": { "children": [2] } } });
        assert!(changes(&now, &grid).is_none(), "a grid");
        let mut more = now.clone();
        more["desks"][""]["devices"] = now["desks"][""]["timeline"].clone();
        assert!(changes(&now, &more).is_none(), "another page");
        let mut lost = now.clone();
        lost["desks"][""]["timeline"]["tree"]["root"] = Value::Null;
        assert!(changes(&now, &lost).is_none(), "a tile in no tree");
    }

    #[test]
    fn a_new_tile_comes_alone_into_the_main_window() {
        let mut kept = desk(&[slot(1, "A", 1), slot(2, "B", 1)]);
        kept["desks"][""]["timeline"]["widgets"]["slots"][1]["frame"]["placement"]["viewport"] = json!(4);
        let page = Page::of(&kept["desks"][""]["timeline"]).ok().expect("a page");
        let only = page.only(SlotId(2), &kept["version"], "timeline").expect("a tile of it");
        let desk = &only["desks"][""]["timeline"];
        assert_eq!(desk["widgets"]["slots"], json!([slot(2, "B", 1)]));
        assert_eq!(desk["tree"]["tiles"]["tiles"], json!({ "1": { "Pane": 2 } }));
        assert_eq!(only["version"], kept["version"]);
    }
}
