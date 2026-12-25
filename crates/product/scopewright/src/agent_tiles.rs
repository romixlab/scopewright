//! The agents' tiles of a window (AI-25): they belong to the app, so they stand in the same place whichever project shows.
//!
//! The shell keeps a desk per project. So the agents' tiles lie on the desk in front, and go along to the next one: [lift]
//! takes them out of one desk with where they stood, [set_down] puts them on another around that project's own tiles.
//! Their programs run on: a tile built again shows the program it left. One popped out into an OS window of its own stays there
//! until its desk closes.
//!
//! A project's own layout holds none. One saved by an older version may: it becomes a stopped tile of the app ([as_presets]).

use serde_json::Value;
use sw_agent_ui::{is_agent, kept_of, tile_of};
use sw_panels::tile::held;
use ve_app::{ArrangementError, Grid, Node, Shell, Side, SlotId};

use crate::own_tabs::BESIDE_SHARE;
use crate::pages::Page;
use crate::window::{Anchor, anchor};

/// Most tiles of agents taken over from the layout of one project that an older version saved.
const OLD_TILES_MAX: usize = 4;

/// Which of a desk's agents' tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Which {
    /// Those in the main window.
    Main,
    /// Those in other OS windows too.
    All,
}

/// The agents' tiles of a desk, on their way to another.
#[derive(Debug, Clone)]
pub(crate) struct Lifted {
    /// The tiles, in the shell's own form.
    tiles: Value,
    /// Where they stood in the main window, by page.
    pages: Vec<(String, Stand)>,
}

/// Where the agents' tiles of a page stood around the other ones. A tile is told by its place among them, in the order they
/// were opened.
#[derive(Debug, Clone, PartialEq, Default)]
struct Stand {
    /// `None` when all were tabs beside other widgets.
    shape: Option<Shape>,
    /// Those on tabs beside other widgets.
    tabbed: Vec<usize>,
    /// The one of them in front there.
    front: Option<usize>,
}

/// A page's tiles with a hole for those of a project.
#[derive(Debug, Clone, PartialEq)]
enum Shape {
    Row(Vec<(f32, Self)>),
    Column(Vec<(f32, Self)>),
    Agents { tabs: Vec<usize>, active: Option<usize> },
    Rest,
}

impl Shape {
    fn has_rest(&self) -> bool {
        match self {
            Self::Row(parts) | Self::Column(parts) => parts.iter().any(|(_, part)| part.has_rest()),
            Self::Agents { .. } => false,
            Self::Rest => true,
        }
    }
}

/// The parts of `node` that hold no tile of `agents` alone, each with its share of the page, in the order of [Reader].
fn rests(node: &Node, agents: &[SlotId], share: f32, found: &mut Vec<f32>) {
    let slots = node.slots();
    if !slots.iter().any(|slot| agents.contains(slot)) {
        return found.push(share);
    }
    match node {
        Node::Horizontal(parts) | Node::Vertical(parts) => {
            let whole: f32 = parts.iter().map(|(share, _)| share).sum();
            for (part, inner) in parts {
                rests(inner, agents, share * part / whole.max(f32::EPSILON), found);
            }
        }
        Node::Tabs { .. } if slots.iter().all(|slot| agents.contains(slot)) => {}
        Node::Tabs { .. } => found.push(share),
    }
}

/// Reads the [Stand] of the tiles of `agents`, with the hole in place of the largest part.
struct Reader<'a> {
    agents: &'a [SlotId],
    /// Which part is the hole.
    hole: usize,
    /// How many parts were met.
    met: usize,
    stand: Stand,
}

impl Reader<'_> {
    fn at(&self, slot: SlotId) -> Option<usize> {
        self.agents.iter().position(|agent| *agent == slot)
    }

    /// The hole when the next part is it.
    fn rest(&mut self) -> Option<Shape> {
        let is_hole = self.met == self.hole;
        self.met += 1;
        is_hole.then_some(Shape::Rest)
    }

    fn shape(&mut self, node: &Node) -> Option<Shape> {
        if node.slots().iter().all(|slot| self.at(*slot).is_none()) {
            return self.rest();
        }
        match node {
            Node::Horizontal(parts) => self.split(parts, Shape::Row),
            Node::Vertical(parts) => self.split(parts, Shape::Column),
            Node::Tabs { tabs, active } => {
                let its: Vec<usize> = tabs.iter().filter_map(|slot| self.at(*slot)).collect();
                let active = active.and_then(|slot| self.at(slot));
                if its.len() == tabs.len() {
                    return Some(Shape::Agents { tabs: its, active });
                }
                let hole = self.rest();
                self.stand.tabbed.extend(its);
                if hole.is_some() {
                    self.stand.front = active;
                }
                hole
            }
        }
    }

    fn split(&mut self, parts: &[(f32, Node)], of: fn(Vec<(f32, Shape)>) -> Shape) -> Option<Shape> {
        let mut read: Vec<(f32, Shape)> = parts.iter().filter_map(|(share, part)| Some((*share, self.shape(part)?))).collect();
        match read.len() {
            0 | 1 => read.pop().map(|(_, only)| only),
            _ => Some(of(read)),
        }
    }
}

/// Where `agents` stand in `root`.
fn stand(root: &Node, agents: &[SlotId]) -> Stand {
    let mut shares = Vec::new();
    rests(root, agents, 1.0, &mut shares);
    let largest = shares.iter().enumerate().max_by(|(_, a), (_, b)| a.total_cmp(b));
    let hole = largest.map_or(usize::MAX, |(index, _)| index);
    let mut reader = Reader { agents, hole, met: 0, stand: Stand::default() };
    let shape = reader.shape(root);
    Stand {
        shape: shape.filter(|shape| *shape != Shape::Rest),
        ..reader.stand
    }
}

/// The tiles of the widgets `at` numbers; one that is gone leaves its room.
fn tabs(at: &[usize], active: Option<usize>, slots: &[Option<SlotId>]) -> Option<Node> {
    let slot = |at: &usize| slots.get(*at).copied().flatten();
    let tabs: Vec<SlotId> = at.iter().filter_map(slot).collect();
    let active = active.as_ref().and_then(slot).or_else(|| tabs.first().copied());
    (!tabs.is_empty()).then_some(Node::Tabs { tabs, active })
}

/// `shape` with `rest` in its hole.
fn filled(shape: &Shape, rest: Option<&Node>, slots: &[Option<SlotId>]) -> Option<Node> {
    let split = |parts: &[(f32, Shape)]| -> Vec<(f32, Node)> {
        parts.iter().filter_map(|(share, part)| Some((*share, filled(part, rest, slots)?))).collect()
    };
    match shape {
        Shape::Rest => rest.cloned(),
        Shape::Agents { tabs: at, active } => tabs(at, *active, slots),
        Shape::Row(parts) => Some(split(parts)).filter(|parts| !parts.is_empty()).map(Node::Horizontal),
        Shape::Column(parts) => Some(split(parts)).filter(|parts| !parts.is_empty()).map(Node::Vertical),
    }
}

/// Adds `added` to the tabs of `node` that hold `beside`, else to its first ones; whether they are in.
fn add_tabs(node: &mut Node, added: &[SlotId], (front, beside): (Option<SlotId>, Option<SlotId>)) -> bool {
    match node {
        Node::Horizontal(parts) | Node::Vertical(parts) => {
            let holds = |part: &Node| beside.is_some_and(|slot| part.slots().contains(&slot));
            let at = parts.iter().position(|(_, part)| holds(part)).unwrap_or(0);
            parts.get_mut(at).is_some_and(|(_, part)| add_tabs(part, added, (front, beside)))
        }
        Node::Tabs { tabs, active } => {
            tabs.extend(added);
            *active = front.or(*active);
            true
        }
    }
}

impl Stand {
    /// The page with `rest`, a project's own tiles, and the agents' widgets `slots`; `beside` is the widget whose tabs those
    /// join that stood on tabs.
    fn around(&self, rest: Option<Node>, slots: &[Option<SlotId>], beside: Option<SlotId>) -> Option<Node> {
        let tabbed = tabs(&self.tabbed, self.front, slots);
        let rest = match (rest, tabbed) {
            (Some(mut rest), Some(tabbed)) => {
                let front = self.front.and_then(|at| slots.get(at).copied().flatten());
                add_tabs(&mut rest, &tabbed.slots(), (front, beside));
                Some(rest)
            }
            (rest, tabbed) => rest.or(tabbed),
        };
        let Some(shape) = &self.shape else { return rest };
        let around = filled(shape, rest.as_ref(), slots);
        match (rest, around) {
            (Some(rest), Some(agents)) if !shape.has_rest() => {
                Some(Node::Horizontal(vec![(1.0 - BESIDE_SHARE, rest), (BESIDE_SHARE, agents)]))
            }
            (rest, around) => around.or(rest),
        }
    }
}

/// The widgets in the main window of `grids`.
fn in_main(grids: &[Grid]) -> Vec<SlotId> {
    let Some(main) = grids.iter().find(|grid| grid.window.is_main()) else {
        return Vec::new();
    };
    main.root.iter().flat_map(Node::slots).chain(main.floating.iter().copied()).collect()
}

/// The agents' tiles in the main window on `page` of the desk `owner`, in the order they were opened, each with where it is
/// held in memory.
fn agents_on(shell: &Shell, owner: &str, page: &str) -> Vec<(SlotId, usize)> {
    let main = in_main(&shell.grids(owner, page));
    let here = shell.open_widgets().filter(|open| open.owner == owner && open.page == page);
    let agents = here.filter(|open| is_agent(open.widget) && main.contains(&open.slot));
    agents.map(|open| (open.slot, held(open.widget))).collect()
}

/// The agents' tiles of the desk `owner` of `shell`, for another desk; `None` when it has none. Those of [Which::Main] are
/// taken out. The desk is to be closed after [Which::All].
///
/// # Errors
///
/// When the desk cannot be read; it stays as it is.
pub(crate) fn lift(shell: &mut Shell, owner: &str, which: Which) -> Result<Option<Lifted>, ArrangementError> {
    let pages: Vec<String> = shell.desks().filter(|(of, _)| *of == owner).map(|(_, page)| page.to_owned()).collect();
    let mut stands = Vec::new();
    let mut its = Vec::new();
    for page in pages {
        let agents = agents_on(shell, owner, &page);
        if agents.is_empty() {
            continue;
        }
        let slots: Vec<SlotId> = agents.iter().map(|(slot, _)| *slot).collect();
        its.extend(agents.into_iter().map(|(_, held)| held));
        let root = shell.grids(owner, &page).into_iter().find(|grid| grid.window.is_main()).and_then(|grid| grid.root);
        stands.push((page, root.map(|root| stand(&root, &slots)).unwrap_or_default()));
    }
    if which == Which::Main {
        if its.is_empty() {
            return Ok(None);
        }
        let tiles = shell.arrangement_of(owner, |widget, _| its.contains(&held(widget)))?;
        shell.retain(move |widget, _| !its.contains(&held(widget)));
        return Ok(Some(Lifted { tiles, pages: stands }));
    }
    let tiles = shell.arrangement_of(owner, |widget, _| is_agent(widget))?;
    let has_any = tiles
        .get("desks")
        .and_then(Value::as_object)
        .is_some_and(|desks| desks.values().any(|pages| pages.as_object().is_some_and(|p| !p.is_empty())));
    Ok(has_any.then_some(Lifted { tiles, pages: stands }))
}

/// The room for `page` of the desk in front as it is before tiles are set down.
struct Before {
    page: String,
    /// The project's own tiles; `None` for a page never shown.
    own: Option<Grid>,
    slots: Vec<SlotId>,
}

/// Puts the tiles `lifted` on the desk in front of `shell`, where they stood around that project's own. A tile whose program
/// another one there shows stays out.
///
/// # Errors
///
/// When the tiles cannot be read.
pub(crate) fn set_down(shell: &mut Shell, lifted: Lifted) -> Result<(), ArrangementError> {
    let owner = shell.owner().to_owned();
    let there: Vec<_> = shell
        .open_widgets()
        .filter(|open| open.owner == owner)
        .filter_map(|open| tile_of(open.widget))
        .collect();
    let before = |page: &String| Before {
        page: page.clone(),
        own: shell.grids(&owner, page).into_iter().find(|grid| grid.window.is_main()),
        slots: in_main(&shell.grids(&owner, page)),
    };
    let before: Vec<Before> = lifted.pages.iter().map(|(page, _)| before(page)).collect();
    shell.arrange_beside(&owner, lifted.tiles)?;
    let mut twice = Vec::new();
    for ((page, stand), before) in lifted.pages.iter().zip(before) {
        let new: Vec<(SlotId, usize)> = agents_on(shell, &owner, page)
            .into_iter()
            .filter(|(slot, _)| !before.slots.contains(slot))
            .collect();
        let is_twice = |at: usize| {
            let mut open = shell.open_widgets();
            open.any(|open| held(open.widget) == at && tile_of(open.widget).is_some_and(|tile| there.contains(&tile)))
        };
        let slots: Vec<Option<SlotId>> = new.iter().map(|(slot, at)| Some(*slot).filter(|_| !is_twice(*at))).collect();
        twice.extend(new.iter().map(|(_, at)| *at).filter(|at| is_twice(*at)));
        place(shell, before, (stand, &slots));
    }
    if !twice.is_empty() {
        shell.retain(move |widget, _| !twice.contains(&held(widget)));
    }
    Ok(())
}

/// Gives the page `before` of the desk in front its tiles with the agents' `slots` around them as `stand` says.
fn place(shell: &mut Shell, before: Before, (stand, slots): (&Stand, &[Option<SlotId>])) {
    let owner = shell.owner().to_owned();
    let page = before.page;
    let anchor = Page::of(&page).and_then(anchor);
    if before.own.is_none()
        && shell.page() == page
        && let Some(Anchor { new, .. }) = &anchor
    {
        // the page would open with it; the others get it as they are shown
        shell.open_widget_beside(new(), Side::Left, 1.0 - BESIDE_SHARE);
    }
    let its_anchor = anchor.and_then(|Anchor { is, .. }| {
        let mut here = shell.open_widgets().filter(|open| open.owner == owner && open.page == page);
        here.find(|open| is(open.widget)).map(|open| open.slot)
    });
    let own = match before.own {
        Some(grid) => grid.root,
        None => its_anchor.map(|slot| Node::Tabs { tabs: vec![slot], active: Some(slot) }),
    };
    let mut grids = shell.grids(&owner, &page);
    let Some(main) = grids.iter_mut().find(|grid| grid.window.is_main()) else {
        return;
    };
    main.root = stand.around(own, slots, its_anchor);
    if shell.set_grids(&owner, &page, grids).is_err() {
        // nothing moved: the tiles stay as tabs, where they were added
        logweaver_marks::warn!("an agent's tile did not go back to its place");
    }
}

/// Leaves of each agent's tile in `arrangement`, which an older version saved with a project, its preset alone: the tile is a
/// new one of the app, and nothing starts in it.
pub(crate) fn as_presets(arrangement: &mut Value) {
    match arrangement {
        Value::Array(all) => all.iter_mut().for_each(as_presets),
        Value::Object(fields) if fields.get("type").is_some_and(|name| name == sw_agent_ui::AGENT_WIDGET) => {
            fields.retain(|key, _| matches!(key.as_str(), "type" | "preset"));
        }
        Value::Object(fields) => fields.values_mut().for_each(as_presets),
        _ => {}
    }
}

/// Where the agents' tiles of the desk `owner` are held in memory.
pub(crate) fn all_on(shell: &Shell, owner: &str) -> Vec<usize> {
    let here = shell.open_widgets().filter(|open| open.owner == owner && is_agent(open.widget));
    here.map(|open| held(open.widget)).collect()
}

/// Closes those of the tiles `old`, taken over from a project's layout, that are too many: past [OLD_TILES_MAX], without a
/// preset, or of one that another stopped tile has.
pub(crate) fn thin_out(shell: &mut Shell, old: &[usize]) {
    let stopped = |widget| kept_of(widget).filter(|kept| kept.tile.is_none()).and_then(|kept| kept.preset);
    let others = shell.widgets().filter(|widget| !old.contains(&held(*widget)));
    let mut presets: Vec<_> = others.filter_map(stopped).collect();
    let mut stay = Vec::new();
    for widget in shell.widgets().filter(|widget| old.contains(&held(*widget))) {
        if let Some(preset) = stopped(widget).filter(|preset| !presets.contains(preset) && stay.len() < OLD_TILES_MAX) {
            presets.push(preset);
            stay.push(held(widget));
        }
    }
    let goes: Vec<usize> = old.iter().copied().filter(|at| !stay.contains(at)).collect();
    if !goes.is_empty() {
        shell.retain(move |widget, _| !goes.contains(&held(widget)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(slots: &[u64]) -> Node {
        let tabs: Vec<SlotId> = slots.iter().map(|slot| SlotId(*slot)).collect();
        Node::Tabs { active: tabs.first().copied(), tabs }
    }

    /// The page `root` with the agents `from` set down around `own` as `to`.
    fn moved(root: &Node, from: &[u64], own: Option<Node>, to: &[u64]) -> Option<Node> {
        let from: Vec<SlotId> = from.iter().map(|slot| SlotId(*slot)).collect();
        let to: Vec<Option<SlotId>> = to.iter().map(|slot| Some(SlotId(*slot))).collect();
        stand(root, &from).around(own, &to, None)
    }

    #[test]
    fn an_agent_keeps_its_side_and_its_share_around_another_projects_tiles() {
        let page = Node::Horizontal(vec![(3.0, Node::Vertical(vec![(1.0, one(&[1])), (2.0, one(&[2]))])), (1.0, one(&[7]))]);
        let next = moved(&page, &[7], Some(one(&[1])), &[4]);
        let there = Node::Horizontal(vec![(3.0, one(&[1])), (1.0, one(&[4]))]);
        assert_eq!(next, Some(there.clone()));
        let own = Node::Vertical(vec![(1.0, one(&[1])), (2.0, one(&[2]))]);
        assert_eq!(moved(&there, &[4], Some(own), &[7]), Some(page), "and back again");
    }

    #[test]
    fn an_agent_between_the_projects_tiles_goes_beside_the_largest() {
        let page = Node::Horizontal(vec![(1.0, one(&[1])), (1.0, one(&[7])), (4.0, one(&[2]))]);
        assert_eq!(
            moved(&page, &[7], Some(one(&[1])), &[4]),
            Some(Node::Horizontal(vec![(1.0, one(&[4])), (4.0, one(&[1]))]))
        );
    }

    #[test]
    fn an_agent_on_a_tab_beside_the_timeline_is_a_tab_there_again() {
        let page = Node::Tabs { tabs: vec![SlotId(1), SlotId(7)], active: Some(SlotId(7)) };
        let next = Node::Tabs { tabs: vec![SlotId(2), SlotId(4)], active: Some(SlotId(4)) };
        assert_eq!(moved(&page, &[7], Some(one(&[2])), &[4]), Some(next));
        assert_eq!(moved(&page, &[7], None, &[4]), Some(one(&[4])), "alone where the project has no tile");
    }

    #[test]
    fn agents_alone_on_a_page_stand_beside_the_tiles_of_the_next() {
        let next = moved(&one(&[7]), &[7], Some(one(&[1])), &[4]);
        assert_eq!(next, Some(Node::Horizontal(vec![(1.0 - BESIDE_SHARE, one(&[1])), (BESIDE_SHARE, one(&[4]))])));
    }

    #[test]
    fn a_tile_of_an_old_layout_keeps_its_preset_alone() {
        let mut old = json!({"slots": [
            {"id": 1, "widget": {"type": "AgentWidget", "tile": 12, "preset": "claude", "name": "Claude 2"}},
            {"id": 2, "widget": {"type": "TimelinePanel", "name": "kept"}},
        ]});
        as_presets(&mut old);
        assert_eq!(old["slots"][0]["widget"], json!({"type": "AgentWidget", "preset": "claude"}));
        assert_eq!(old["slots"][1]["widget"]["name"], "kept");
    }
}
