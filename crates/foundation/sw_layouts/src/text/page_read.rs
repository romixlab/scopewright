//! Reads the tree of a page as the shell saves it.

use super::page::{MAIN, Stands, widget_told};
use super::value::{Fields, number, read_held};
use super::{TEXT_WINDOWS_MAX, TILES_MAX, Tracks};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use ww_kdl::{Entry, LineError, Node, Reason, Words};

/// What may stand in a container.
const TILES: [&str; 4] = ["tile", "tabs", "row", "column"];
/// What may stand in a window.
const IN_WINDOW: [&str; 7] = ["tile", "tabs", "row", "column", "loose", "floating", "alone"];
/// What may stand in a page: that of its main window, and more.
const IN_PAGE: [&str; 9] = ["tile", "tabs", "row", "column", "loose", "floating", "window", "last-shown", "more"];
/// What may stand in a tile.
const IN_TILE: [&str; 3] = ["shows", "frame", "more"];

/// How many more tiles and windows a text may have.
pub(super) struct Room {
    tiles: usize,
    windows: usize,
}

impl Default for Room {
    fn default() -> Self {
        Self { tiles: TILES_MAX, windows: TEXT_WINDOWS_MAX }
    }
}

impl Room {
    pub(super) fn take_window(&mut self, node: Node<'_>) -> Result<(), LineError> {
        self.windows = less(node, self.windows, ("windows", TEXT_WINDOWS_MAX))?;
        Ok(())
    }

    fn take_tile(&mut self, node: Node<'_>) -> Result<(), LineError> {
        self.tiles = less(node, self.tiles, ("tiles", TILES_MAX))?;
        Ok(())
    }
}

/// One less than `left`; refuses `node` where none is left of `max`.
fn less(node: Node<'_>, left: usize, (what, max): (&'static str, usize)) -> Result<usize, LineError> {
    left.checked_sub(1).ok_or_else(|| {
        let max = u32::try_from(max).expect("a limit of this crate fits");
        node.error(Reason::OverLimit { what, max })
    })
}

/// What holds a tile, which says what the tile may say of itself.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Within {
    Window,
    Split,
    Tabs,
}

/// A tile or a container just read.
struct Built {
    /// Its number in the tree.
    id: u64,
    share: Option<f64>,
    is_front: bool,
}

/// The containers and panes of one window, numbered as they are read.
#[derive(Default)]
struct Grove {
    tiles: Fields,
    next: u64,
    root: Option<u64>,
}

impl Grove {
    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The tree as the shell saves it, under the number `id`.
    fn tree(self, id: u64) -> Value {
        json!({
            "id": id,
            "root": self.root,
            "tiles": { "next_tile_id": self.next + 1, "tiles": self.tiles, "invisible": [] },
            "height": null,
            "width": null,
        })
    }
}

/// What a page says beside its tiles.
struct Parts {
    /// The tree of the main window.
    main: Grove,
    /// The numbers of its windows.
    windows: BTreeSet<u32>,
    /// The tiles in the order they were shown last.
    shown: Vec<u32>,
    more: Fields,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            main: Grove::default(),
            windows: BTreeSet::from([MAIN]),
            shown: Vec::new(),
            more: Map::new(),
        }
    }
}

/// The tiles in a container.
#[derive(Default)]
struct Held {
    children: Vec<u64>,
    shares: Fields,
    /// The tab in front.
    active: Option<u64>,
}

/// What a tile says before its block.
struct Head<'t> {
    /// Its number, where it has one.
    number: Option<Entry<'t>>,
    /// The type of its widget.
    kind: Entry<'t>,
    place: Built,
}

/// What the block of a tile says.
#[derive(Default)]
struct Contents {
    /// What its widget saved.
    widget: Fields,
    frame: Fields,
    more: Fields,
}

/// Reads one page.
pub(super) struct PageReader<'r> {
    room: &'r mut Room,
    tracks: &'r dyn Tracks,
    /// The numbers the text gives to tiles of the page.
    taken: BTreeSet<u32>,
    /// The number for the next tile without one.
    free: u32,
    slots: Vec<Value>,
    extra: Fields,
}

impl<'r> PageReader<'r> {
    pub(super) fn new(room: &'r mut Room, tracks: &'r dyn Tracks) -> Self {
        Self {
            room,
            tracks,
            taken: BTreeSet::new(),
            free: 0,
            slots: Vec::new(),
            extra: Map::new(),
        }
    }

    /// The page `node`, headed `title`, as the shell saves it.
    pub(super) fn read(mut self, node: Node<'_>, title: &str) -> Result<Value, LineError> {
        self.free = free_after(node)?;
        let mut parts = Parts::default();
        for child in node.children() {
            self.read_part(child, &mut parts)?;
        }
        let mut desk = parts.more;
        let fields = [
            ("title", title.into()),
            ("widgets", json!({ "slots": self.slots, "next_id": self.free, "scope": "" })),
            ("tree", parts.main.tree(1)),
            ("extra", Value::Object(self.extra)),
        ];
        desk.extend(fields.map(|(name, value)| (name.to_owned(), value)));
        if !parts.shown.is_empty() {
            desk.insert("shown".to_owned(), parts.shown.into());
        }
        Ok(Value::Object(desk))
    }

    /// Reads `node`, a node of the page, into `parts`.
    fn read_part(&mut self, node: Node<'_>, parts: &mut Parts) -> Result<(), LineError> {
        node.is_called(&IN_PAGE)?;
        match node.name() {
            "window" => return self.read_window(node, &mut parts.windows),
            "last-shown" => parts.shown = numbers(node)?,
            "more" => parts.more = read_held(node, self.tracks)?,
            _ => return self.read_in_window(node, MAIN, &mut parts.main),
        }
        Ok(())
    }

    fn read_window(&mut self, node: Node<'_>, windows: &mut BTreeSet<u32>) -> Result<(), LineError> {
        self.room.take_window(node)?;
        let window = new_window(node, windows)?;
        let mut grove = Grove::default();
        for child in node.children() {
            child.is_called(&IN_WINDOW)?;
            self.read_in_window(child, window, &mut grove)?;
        }
        if grove.root.is_some() {
            self.extra.insert(window.to_string(), grove.tree(u64::from(window) + 2));
        }
        Ok(())
    }

    /// Reads `node`, the tree of `window` or a group of its tiles outside of that.
    fn read_in_window(&mut self, node: Node<'_>, window: u32, grove: &mut Grove) -> Result<(), LineError> {
        let stands = match node.name() {
            "loose" => Stands::Docked,
            "floating" => Stands::Floating,
            "alone" => Stands::Alone,
            _ => return self.read_root(node, window, grove),
        };
        node.words()?.finish()?;
        for child in node.children() {
            child.is_called(&["tile"])?;
            self.read_slot((child, Within::Window), (window, stands))?;
        }
        Ok(())
    }

    /// Reads `node`, the one tile or container that `window` holds.
    fn read_root(&mut self, node: Node<'_>, window: u32, grove: &mut Grove) -> Result<(), LineError> {
        if grove.root.is_some() {
            return Err(node.refuse("a window holds one tile or container: put several in a `row`, a `column` or `tabs`"));
        }
        grove.root = Some(self.read_tile((node, Within::Window), window, grove)?.id);
        Ok(())
    }

    /// Reads a tile or a container with all in it.
    fn read_tile(&mut self, (node, within): (Node<'_>, Within), window: u32, grove: &mut Grove) -> Result<Built, LineError> {
        node.is_called(&TILES)?;
        let id = grove.number();
        if node.name() == "tile" {
            let (slot, built) = self.read_slot((node, within), (window, Stands::Docked))?;
            grove.tiles.insert(id.to_string(), json!({ "Pane": slot }));
            return Ok(Built { id, ..built });
        }
        let mut words = node.words()?;
        let built = in_it(&mut words, within)?;
        words.finish()?;
        let container = self.read_container(node, window, grove)?;
        grove.tiles.insert(id.to_string(), json!({ "Container": container }));
        Ok(Built { id, ..built })
    }

    /// The container `node` as the shell saves it, all in it read.
    fn read_container(&mut self, node: Node<'_>, window: u32, grove: &mut Grove) -> Result<Value, LineError> {
        if node.name() == "tabs" {
            let Held { children, active, .. } = self.read_children((node, Within::Tabs), window, grove)?;
            return Ok(json!({ "Tabs": { "children": children, "active": active } }));
        }
        let dir = if node.name() == "row" { "Horizontal" } else { "Vertical" };
        let Held { children, shares, .. } = self.read_children((node, Within::Split), window, grove)?;
        Ok(json!({ "Linear": { "children": children, "dir": dir, "shares": { "shares": shares } } }))
    }

    /// Reads the tiles of the container `node`, which is `inside` to them.
    fn read_children(&mut self, (node, inside): (Node<'_>, Within), window: u32, grove: &mut Grove) -> Result<Held, LineError> {
        let mut held = Held::default();
        for child in node.children() {
            let read = self.read_tile((child, inside), window, grove)?;
            if read.is_front && held.active.replace(read.id).is_some() {
                return Err(child.refuse("one of the tabs is in front, and this is the second"));
            }
            if let Some(share) = read.share {
                held.shares.insert(read.id.to_string(), share.into());
            }
            held.children.push(read.id);
        }
        Ok(held)
    }

    /// Reads the tile `node`, which stands in `window`; its number, and what it says of its place.
    fn read_slot(&mut self, (node, within): (Node<'_>, Within), (window, stands): (u32, Stands)) -> Result<(u32, Built), LineError> {
        self.room.take_tile(node)?;
        let Head { number, kind, place: built } = head_of(node, within)?;
        let number = self.number_for(node, number)?;
        let Contents { mut widget, mut frame, more: mut slot } = self.read_contents(node)?;
        widget.insert("type".to_owned(), kind.text()?.into());
        let place = json!({ "viewport": window, "floating": stands == Stands::Floating, "alone": stands == Stands::Alone });
        frame.insert("placement".to_owned(), place);
        slot.insert("id".to_owned(), number.into());
        slot.insert("widget".to_owned(), widget_told(&Value::Object(widget)).clone());
        slot.insert("frame".to_owned(), Value::Object(frame));
        self.slots.push(Value::Object(slot));
        Ok((number, built))
    }

    /// The number of the tile `node`: the one `given`, which no other tile has, else the next free one.
    fn number_for(&mut self, node: Node<'_>, given: Option<Entry<'_>>) -> Result<u32, LineError> {
        let Some(given) = given else {
            let own = self.free;
            self.free = own.checked_add(1).ok_or_else(|| node.refuse("no number is left for this tile"))?;
            return Ok(own);
        };
        let own = given.whole::<u32>()?;
        if !self.taken.insert(own) {
            return Err(given.refuse("another tile of the page has this number"));
        }
        Ok(own)
    }

    fn read_contents(&self, tile: Node<'_>) -> Result<Contents, LineError> {
        let mut contents = Contents::default();
        for child in tile.children() {
            child.is_called(&IN_TILE)?;
            let fields = read_held(child, self.tracks)?;
            match child.name() {
                "shows" => contents.widget = fields,
                "frame" => contents.frame = fields,
                _ => contents.more = fields,
            }
        }
        Ok(contents)
    }
}

/// The number of the window `node`, which none of `windows` has yet.
fn new_window(node: Node<'_>, windows: &mut BTreeSet<u32>) -> Result<u32, LineError> {
    let mut words = node.words()?;
    let number = words.required_argument("the number of the window")?;
    words.finish()?;
    let window = number.whole::<u32>()?;
    if !windows.insert(window) {
        return Err(number.refuse("another window has this number; the main one is 0 and has no node"));
    }
    Ok(window)
}

/// What the tile `node` says before its block.
fn head_of(node: Node<'_>, within: Within) -> Result<Head<'_>, LineError> {
    let mut words = node.words()?;
    let first = words.required_argument("the type of the tile")?;
    let (number, kind) = if first.is_text() {
        (None, first)
    } else {
        (Some(first), words.required_argument("the type of the tile")?)
    };
    let place = in_it(&mut words, within)?;
    words.finish()?;
    Ok(Head { number, kind, place })
}

/// What a tile or a container says of its place in what holds it: its share of a split, or that it is the tab in front.
fn in_it(words: &mut Words<'_>, within: Within) -> Result<Built, LineError> {
    let mut built = Built { id: 0, share: None, is_front: false };
    match within {
        Within::Window => {}
        Within::Split => {
            if let Some(share) = words.property("share") {
                let given = number(&share)?.as_f64().filter(|given| *given > 0.0);
                built.share = Some(given.ok_or_else(|| share.wants("a number above 0"))?);
            }
        }
        Within::Tabs => built.is_front = words.property("front").map(|front| front.flag()).transpose()?.unwrap_or_default(),
    }
    Ok(built)
}

/// The numbers that are the arguments of `node`.
fn numbers(node: Node<'_>) -> Result<Vec<u32>, LineError> {
    let mut words = node.words()?;
    let all: Vec<_> = std::iter::from_fn(|| words.argument("the number of a tile")).collect();
    words.finish()?;
    node.has_no_children()?;
    all.iter().map(|number| number.whole::<u32>()).collect()
}

/// The first number above those of all tiles in `node`. What a tile itself holds is no tile, also a field called so.
fn free_after(node: Node<'_>) -> Result<u32, LineError> {
    let mut free = 0;
    for child in node.children() {
        if child.name() != "tile" {
            free = free.max(free_after(child)?);
            continue;
        }
        let first = child.words()?.argument("the number of the tile");
        if let Some(number) = first.filter(|first| !first.is_text()) {
            let next = number.whole::<u32>()?.checked_add(1);
            free = free.max(next.ok_or_else(|| number.refuse("the number of a tile is not that large"))?);
        }
    }
    Ok(free)
}
