//! A page of the shell's arrangement as the shell saves it: its tiles by number, where each stands, and the trees of its
//! windows.

use super::value::Fields;
use serde_json::Value;
use std::collections::BTreeSet;

/// The type under which the shell saves a widget that it could not read, with the widget's own state inside.
const UNREAD: &str = "ve_app::Unread";
/// Most containers of a tree that stand in each other.
const TREE_DEPTH_MAX: u8 = 32;
/// The main window's number.
pub(super) const MAIN: u32 = 0;

/// How a tile stands in its window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stands {
    /// Among the others.
    Docked,
    /// Over the others.
    Floating,
    /// Alone in the window.
    Alone,
}

/// A tile of a page.
pub(super) struct Slot<'v> {
    /// Its number on the page.
    pub(super) number: u32,
    /// The number of its window.
    pub(super) window: u32,
    pub(super) stands: Stands,
    /// The type of its widget.
    pub(super) kind: &'v str,
    /// What its widget saved, with the type.
    pub(super) widget: &'v Fields,
    /// All the shell saved of it.
    pub(super) saved: &'v Fields,
}

/// A page whose form is known.
pub(super) struct Page<'v> {
    pub(super) slots: Vec<Slot<'v>>,
    pub(super) desk: &'v Fields,
}

/// The state of `widget` itself: the one inside where the shell could not read it, and keeps it whole.
#[must_use]
pub fn widget_told(widget: &Value) -> &Value {
    let mut told = widget;
    while told.get("type").and_then(Value::as_str) == Some(UNREAD) {
        match told.get("saved") {
            Some(saved) if saved.is_object() => told = saved,
            _ => break,
        }
    }
    told
}

/// What `frame`, the state of a tile's frame, says beyond the defaults and the place of the tile.
#[must_use]
pub fn frame_told(frame: &Value) -> serde_json::Map<String, Value> {
    let fields = frame.as_object().into_iter().flatten();
    let is_default = |value: &Value| matches!(value, Value::Null | Value::Bool(false)) || value == "Auto";
    fields
        .filter(|(name, value)| *name != "placement" && !is_default(value))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

impl<'v> Slot<'v> {
    fn of(saved: &'v Value) -> Option<Self> {
        let all = saved.as_object()?;
        let widget = widget_told(all.get("widget")?).as_object()?;
        let (window, stands) = place_of(all.get("frame"))?;
        Some(Self {
            number: whole(all.get("id")?)?,
            window,
            stands,
            kind: widget.get("type")?.as_str()?,
            widget,
            saved: all,
        })
    }
}

/// The window that `frame`, the state of a tile's frame, names, and how the tile stands there; docked in the main one where
/// it says nothing.
fn place_of(frame: Option<&Value>) -> Option<(u32, Stands)> {
    let place = frame.and_then(|frame| frame.get("placement"));
    let is = |flag: &str| place.and_then(|place| place.get(flag)).and_then(Value::as_bool) == Some(true);
    let window = match place.and_then(|place| place.get("viewport")) {
        Some(window) => whole(window)?,
        None => MAIN,
    };
    let stands = match (is("alone"), is("floating")) {
        (true, _) => Stands::Alone,
        (false, true) => Stands::Floating,
        (false, false) => Stands::Docked,
    };
    Some((window, stands))
}

/// The number `value`, of a tile or a window.
fn whole(value: &Value) -> Option<u32> {
    u32::try_from(value.as_u64()?).ok()
}

impl<'v> Page<'v> {
    /// The page `desk`; `None` for one of a form that the text has no tree for.
    pub(super) fn of(desk: &'v Value) -> Option<Self> {
        let desk = desk.as_object()?;
        let slots = desk.get("widgets")?.get("slots")?.as_array()?;
        let slots: Vec<Slot<'v>> = slots.iter().map(Slot::of).collect::<Option<_>>()?;
        let numbers: BTreeSet<u32> = slots.iter().map(|slot| slot.number).collect();
        if numbers.len() != slots.len() {
            return None;
        }
        check_trees(desk)?;
        // a tile alone in the main window is none the shell makes
        let is_known = |slot: &Slot<'_>| slot.window != MAIN || slot.stands != Stands::Alone;
        slots.iter().all(is_known).then_some(Self { slots, desk })
    }

    /// The tree of `window`.
    pub(super) fn tree(&self, window: u32) -> Option<&'v Value> {
        if window == MAIN {
            return self.desk.get("tree");
        }
        self.desk.get("extra")?.get(window.to_string())
    }

    /// The windows besides the main one.
    pub(super) fn windows(&self) -> BTreeSet<u32> {
        self.slots.iter().map(|slot| slot.window).filter(|window| *window != MAIN).collect()
    }

    /// The tile `number` where it stands among those of `window`.
    pub(super) fn docked(&self, number: &Value, window: u32) -> Option<&Slot<'v>> {
        let number = whole(number)?;
        let mut slots = self.slots.iter();
        slots.find(|slot| slot.number == number && slot.window == window && slot.stands == Stands::Docked)
    }
}

/// The containers and panes of `tree`, by their numbers.
pub(super) fn tiles_of(tree: &Value) -> Option<&Fields> {
    tree.get("tiles")?.get("tiles")?.as_object()
}

/// Whether the text has a form for the tree of each window of `desk`.
fn check_trees(desk: &Fields) -> Option<()> {
    let extra = desk.get("extra").and_then(Value::as_object).into_iter().flatten();
    for (window, tree) in extra {
        window.parse::<u32>().ok()?;
        check(tree)?;
    }
    check(desk.get("tree")?)
}

/// Whether the text has a form for `tree`: one tree without a loop, of tabs and splits, nothing in it twice or hidden.
fn check(tree: &Value) -> Option<()> {
    let tiles = tiles_of(tree)?;
    let hidden = tree.get("tiles")?.get("invisible").and_then(Value::as_array);
    if hidden.is_some_and(|hidden| !hidden.is_empty()) {
        return None;
    }
    match tree.get("root")? {
        Value::Null => Some(()),
        root => check_tile((tiles, &mut BTreeSet::new(), &mut BTreeSet::new()), root, TREE_DEPTH_MAX),
    }
}

/// [check] of the tile `id` and all in it, with the tiles and the panes met so far.
fn check_tile((tiles, met, panes): (&Fields, &mut BTreeSet<u64>, &mut BTreeSet<u64>), id: &Value, depth: u8) -> Option<()> {
    let id = id.as_u64()?;
    let depth = depth.checked_sub(1)?;
    let tile = tiles.get(&id.to_string()).filter(|_| met.insert(id))?;
    if let Some(pane) = tile.get("Pane") {
        return panes.insert(pane.as_u64()?).then_some(());
    }
    let mut children = children_of(tile.get("Container")?)?.iter();
    children.try_for_each(|child| check_tile((tiles, &mut *met, &mut *panes), child, depth))
}

/// The tiles in `container`, tabs or a split; `None` for one of another form.
fn children_of(container: &Value) -> Option<&Vec<Value>> {
    let linear = container.get("Linear");
    if let Some(linear) = linear {
        matches!(linear.get("dir")?.as_str()?, "Horizontal" | "Vertical").then_some(())?;
    }
    linear.or_else(|| container.get("Tabs"))?.get("children")?.as_array()
}
