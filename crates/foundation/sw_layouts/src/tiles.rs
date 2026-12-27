//! The open tiles of one desk, a project's page, as values (AI-28): the windows with their splits and tabs, what a step
//! of an arrangement makes of them, and what that does to each tile.
//!
//! Nothing here is on screen: the app tells its tiles, and is given them back whole.

mod spots;

pub use spots::{Harm, Spot};

use sw_api_types::TileNumber;
use sw_layouts_api::{TILE_ENLARGED, TILE_SHARE_MIN, TileShare, TileStepOwned, TilesError, WidgetPlace};
use ww_si::Percent;

/// The number of a window of a desk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowNumber(pub u32);

impl WindowNumber {
    /// The window with the project's tabs. The others are for tiles popped out.
    pub const MAIN: Self = Self(0);
}

/// The share of a tile's room another takes that goes to its side, when none is named.
const HALF: Percent<u8> = Percent::new(50);

/// How far two weights of a split may differ and still be the same.
const SAME: f32 = 1e-3;

/// The desk: its windows, the main one first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tiles {
    /// The windows.
    pub windows: Vec<TileWindow>,
}

/// One window of a desk.
#[derive(Debug, Clone, PartialEq)]
pub struct TileWindow {
    /// Its number.
    pub number: WindowNumber,
    /// Its splits and tabs; `None` without any.
    pub root: Option<Node>,
    /// The tile the window is for alone. It has no others then.
    pub alone: Option<TileNumber>,
    /// The tiles floating over the others.
    pub floating: Vec<TileNumber>,
}

impl TileWindow {
    /// Window `number` without a tile.
    pub const fn empty(number: WindowNumber) -> Self {
        Self { number, root: None, alone: None, floating: Vec::new() }
    }

    fn is_empty(&self) -> bool {
        self.root.is_none() && self.alone.is_none() && self.floating.is_empty()
    }
}

/// Which way a split stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Side by side, left to right.
    Row,
    /// One above the other, top to bottom.
    Column,
}

/// A part of a split: its weight among the others, and what it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// The weight: its share is this over the sum of all.
    pub weight: f32,
    /// What it holds.
    pub node: Node,
}

/// Tabs, or a split.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// A split.
    Split {
        /// Which way it stands.
        axis: Axis,
        /// Its parts in order.
        parts: Vec<Part>,
    },
    /// The tiles on one tab bar and the one in front.
    Tabs {
        /// The tiles, left to right.
        tabs: Vec<TileNumber>,
        /// The one shown.
        front: Option<TileNumber>,
    },
}

/// Where a tile goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Goes {
    /// The side of `at`, or its tabs.
    pub place: WidgetPlace,
    /// The tile it goes to.
    pub at: TileNumber,
    /// The share of that one's room it takes; half when left out.
    pub share: Option<Percent<u8>>,
}

/// The sum of the weights of `parts`.
fn sum(parts: &[Part]) -> f32 {
    parts.iter().map(|part| part.weight).sum()
}

/// The share of each of `parts`, in percent.
pub fn shares(parts: &[Part]) -> Vec<Percent<u8>> {
    let all = sum(parts);
    parts.iter().map(|part| Percent::new((part.weight / all * 100.0).round() as u8)).collect()
}

/// Gives each of `parts`, those of one split, the share that names a tile in it; the others share what is left as they did.
fn share_out(parts: &mut [Part], shares: &[TileShare]) -> Result<(), TilesError> {
    let named = |part: &Part| -> Vec<Percent<u8>> {
        let named = shares.iter().filter(|share| part.node.holds(share.tile));
        named.map(|share| share.share).collect()
    };
    let wanted: Vec<Vec<Percent<u8>>> = parts.iter().map(named).collect();
    if wanted.iter().any(|shares| shares.len() > 1) || shares.iter().any(|share| !is_share(share.share)) {
        return Err(TilesError::BadShares);
    }
    let taken: f32 = shares.iter().map(|share| part_of_one(share.share)).sum();
    let others: f32 = parts.iter().zip(&wanted).filter(|(_, share)| share.is_empty()).map(|(part, _)| part.weight).sum();
    let unnamed: f32 = wanted.iter().filter(|share| share.is_empty()).map(|_| part_of_one(TILE_SHARE_MIN)).sum();
    // all named: together they are the split
    let is_whole = unnamed == 0.0 && (taken - 1.0).abs() < 0.01;
    if !is_whole && (unnamed == 0.0 || taken + unnamed > 1.0 + SAME) {
        return Err(TilesError::BadShares);
    }
    for (part, share) in parts.iter_mut().zip(wanted) {
        part.weight = match share.first() {
            Some(share) => part_of_one(*share),
            None => part.weight / others * (1.0 - taken),
        };
    }
    Ok(())
}

/// `share` as a part of one.
fn part_of_one(share: Percent<u8>) -> f32 {
    f32::from(share.get()) / 100.0
}

impl Node {
    /// `tile` on a tab bar of its own.
    pub fn one(tile: TileNumber) -> Self {
        Self::Tabs { tabs: vec![tile], front: Some(tile) }
    }

    /// Whether `tile` is in it.
    pub fn holds(&self, tile: TileNumber) -> bool {
        match self {
            Self::Split { parts, .. } => parts.iter().any(|part| part.node.holds(tile)),
            Self::Tabs { tabs, .. } => tabs.contains(&tile),
        }
    }

    /// The tiles in it, in their order.
    pub fn tiles(&self) -> Vec<TileNumber> {
        match self {
            Self::Split { parts, .. } => parts.iter().flat_map(|part| part.node.tiles()).collect(),
            Self::Tabs { tabs, .. } => tabs.clone(),
        }
    }

    /// It without `tile`: a split left with one part is that part. `None` when nothing is left.
    fn without(self, tile: TileNumber) -> Option<Self> {
        match self {
            Self::Split { axis, parts } => {
                let left = parts.into_iter().filter_map(|part| Some(Part { node: part.node.without(tile)?, ..part }));
                let mut left: Vec<Part> = left.collect();
                match left.len() {
                    0 | 1 => left.pop().map(|part| part.node),
                    _ => Some(Self::Split { axis, parts: left }),
                }
            }
            Self::Tabs { mut tabs, front } => {
                let at = tabs.iter().position(|tab| *tab == tile);
                tabs.retain(|tab| *tab != tile);
                // as a tab bar does: the neighbour comes to the front
                let next = at.and_then(|at| tabs.get(at).or(tabs.last())).copied();
                let front = if front == Some(tile) { next } else { front };
                (!tabs.is_empty()).then_some(Self::Tabs { tabs, front })
            }
        }
    }

    /// Puts `tile` where `goes` says into the part that holds its tile.
    fn put(&mut self, tile: TileNumber, goes: &Goes) {
        let side = match goes.place {
            WidgetPlace::Beside => Some((Axis::Row, true)),
            WidgetPlace::Left => Some((Axis::Row, false)),
            WidgetPlace::Below => Some((Axis::Column, true)),
            WidgetPlace::Above => Some((Axis::Column, false)),
            WidgetPlace::Tab | WidgetPlace::Unknown(_) => None,
        };
        let Some((axis, is_after)) = side else {
            self.put_tab(tile, goes.at);
            return;
        };
        let share = part_of_one(goes.share.unwrap_or(HALF));
        self.put_side(tile, goes.at, &Side { axis, is_after, share });
    }

    fn put_tab(&mut self, tile: TileNumber, at: TileNumber) {
        match self {
            Self::Split { parts, .. } => {
                for part in parts {
                    part.node.put_tab(tile, at);
                }
            }
            Self::Tabs { tabs, front } => {
                if let Some(after) = tabs.iter().position(|tab| *tab == at) {
                    tabs.insert(after + 1, tile);
                    *front = Some(tile);
                }
            }
        }
    }

    fn put_side(&mut self, tile: TileNumber, at: TileNumber, side: &Side) {
        if let Self::Split { axis, parts } = self {
            let Some(index) = parts.iter().position(|part| part.node.holds(at)) else {
                return;
            };
            let part = &mut parts[index];
            if *axis != side.axis || matches!(part.node, Self::Split { .. }) {
                part.node.put_side(tile, at, side);
                return;
            }
            let room = part.weight;
            part.weight = room * (1.0 - side.share);
            let new = Part { weight: room * side.share, node: Self::one(tile) };
            parts.insert(index + usize::from(side.is_after), new);
            return;
        }
        let old = Part {
            weight: 1.0 - side.share,
            node: std::mem::replace(self, Self::one(tile)),
        };
        let new = Part { weight: side.share, node: Self::one(tile) };
        let parts = if side.is_after { vec![old, new] } else { vec![new, old] };
        *self = Self::Split { axis: side.axis, parts };
    }

    /// The split nearest to the tiles of `shares`: the one that holds all of them, in different parts when they are several.
    fn split_of(&mut self, shares: &[TileShare]) -> Option<&mut Vec<Part>> {
        let Self::Split { parts, .. } = self else { return None };
        let holds_all = |part: &Part| shares.iter().all(|share| part.node.holds(share.tile));
        let within = parts.iter().position(|part| holds_all(part) && matches!(part.node, Self::Split { .. }));
        match within {
            Some(index) => parts[index].node.split_of(shares),
            None => Some(parts),
        }
    }

    /// Gives `tile` most of every split around it, and brings it to the front.
    fn enlarge(&mut self, tile: TileNumber) {
        match self {
            Self::Split { parts, .. } => {
                let others: f32 = parts.iter().filter(|part| !part.node.holds(tile)).map(|part| part.weight).sum();
                let most = part_of_one(TILE_ENLARGED);
                for part in parts.iter_mut().filter(|part| part.node.holds(tile)) {
                    part.weight = part.weight.max(others * most / (1.0 - most));
                    part.node.enlarge(tile);
                }
            }
            Self::Tabs { front, .. } => *front = Some(tile),
        }
    }

    /// Whether `other` is the same, but for what a drawn frame rounds.
    fn is_like(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Split { axis, parts }, Self::Split { axis: other_axis, parts: others }) => {
                let (all, all_others) = (sum(parts), sum(others));
                let pairs = parts.iter().zip(others);
                let mut same = pairs.map(|(a, b)| (a.weight / all - b.weight / all_others).abs() < SAME && a.node.is_like(&b.node));
                axis == other_axis && parts.len() == others.len() && same.all(|same| same)
            }
            (Self::Tabs { .. }, Self::Tabs { .. }) => self == other,
            _ => false,
        }
    }
}

/// A side of a tile.
struct Side {
    axis: Axis,
    is_after: bool,
    /// Of the room of the tile, as a part of one.
    share: f32,
}

/// Whether `share` leaves both tiles visible.
pub fn is_share(share: Percent<u8>) -> bool {
    (TILE_SHARE_MIN.get()..=100 - TILE_SHARE_MIN.get()).contains(&share.get())
}

impl Tiles {
    /// Every tile.
    pub fn all(&self) -> Vec<TileNumber> {
        let of = |window: &TileWindow| {
            let docked = window.root.as_ref().map_or_else(Vec::new, Node::tiles);
            docked.into_iter().chain(window.alone).chain(window.floating.iter().copied()).collect::<Vec<_>>()
        };
        self.windows.iter().flat_map(of).collect()
    }

    /// Whether `other` is the same arrangement, but for what a drawn frame rounds.
    pub fn is_like(&self, other: &Self) -> bool {
        let pairs = self.windows.iter().zip(&other.windows);
        let mut same = pairs.map(|(a, b)| {
            let roots = match (&a.root, &b.root) {
                (Some(a), Some(b)) => a.is_like(b),
                (a, b) => a.is_none() && b.is_none(),
            };
            roots && a.number == b.number && a.alone == b.alone && a.floating == b.floating
        });
        self.windows.len() == other.windows.len() && same.all(|same| same)
    }

    /// Does `steps` in their order. `enlarged` is the desk as it was before a tile was enlarged, which
    /// [TileStep::PutBack](TileStepOwned::PutBack) puts back; `None` while none is.
    ///
    /// # Errors
    ///
    /// Why a step cannot be done; the desk is then half changed and to be dropped.
    pub fn arrange(&mut self, steps: &[TileStepOwned], enlarged: &mut Option<Self>) -> Result<(), TilesError> {
        steps.iter().try_for_each(|step| self.step(step, enlarged))
    }

    fn step(&mut self, step: &TileStepOwned, enlarged: &mut Option<Self>) -> Result<(), TilesError> {
        match step {
            TileStepOwned::Move { tile, place, at, share } => self.move_to(*tile, &Goes { place: *place, at: *at, share: *share }),
            TileStepOwned::Shares { shares } => self.set_shares(shares),
            TileStepOwned::Front(tile) => self.bring_to_front(*tile),
            TileStepOwned::Enlarge(tile) => {
                enlarged.get_or_insert_with(|| self.clone());
                self.enlarge(*tile)
            }
            TileStepOwned::PutBack => {
                *self = self.put_back(enlarged.take().ok_or(TilesError::Nothing)?);
                Ok(())
            }
            TileStepOwned::PopOut(tile) => self.pop_out(*tile),
            TileStepOwned::Unknown(_) => Err(TilesError::Nothing),
        }
    }

    /// Puts `tile`, which is on the desk or a new one, where `goes` says.
    ///
    /// # Errors
    ///
    /// When its place is no tile with others beside it.
    pub fn move_to(&mut self, tile: TileNumber, goes: &Goes) -> Result<(), TilesError> {
        if goes.share.is_some_and(|share| !is_share(share)) {
            return Err(TilesError::BadShares);
        }
        if !self.all().contains(&goes.at) {
            return Err(TilesError::UnknownTile);
        }
        if tile == goes.at {
            return Err(TilesError::TakesNoOther);
        }
        self.take_out(tile);
        let mut roots = self.windows.iter_mut().filter_map(|window| window.root.as_mut());
        let root = roots.find(|root| root.holds(goes.at)).ok_or(TilesError::TakesNoOther)?;
        root.put(tile, goes);
        Ok(())
    }

    /// Takes `tile`, which closed, off the desk.
    pub fn close(&mut self, tile: TileNumber) {
        self.take_out(tile);
    }

    /// Takes `tile` off the desk; a window popped out that is left without one goes.
    fn take_out(&mut self, tile: TileNumber) {
        for window in &mut self.windows {
            window.root = window.root.take().and_then(|root| root.without(tile));
            window.alone = window.alone.filter(|alone| *alone != tile);
            window.floating.retain(|floating| *floating != tile);
        }
        self.windows.retain(|window| window.number == WindowNumber::MAIN || !window.is_empty());
    }

    fn set_shares(&mut self, shares: &[TileShare]) -> Result<(), TilesError> {
        let known = self.all();
        if shares.iter().any(|share| !known.contains(&share.tile)) {
            return Err(TilesError::UnknownTile);
        }
        let mut roots = self.windows.iter_mut().filter_map(|window| window.root.as_mut());
        let root = roots.find(|root| shares.iter().all(|share| root.holds(share.tile)));
        let parts = root
            .filter(|_| !shares.is_empty())
            .and_then(|root| root.split_of(shares))
            .ok_or(TilesError::BadShares)?;
        share_out(parts, shares)
    }

    fn bring_to_front(&mut self, tile: TileNumber) -> Result<(), TilesError> {
        fn bring(node: &mut Node, tile: TileNumber) {
            match node {
                Node::Split { parts, .. } => parts.iter_mut().for_each(|part| bring(&mut part.node, tile)),
                Node::Tabs { tabs, front } if tabs.contains(&tile) => *front = Some(tile),
                Node::Tabs { .. } => {}
            }
        }
        if !self.all().contains(&tile) {
            return Err(TilesError::UnknownTile);
        }
        self.windows.iter_mut().filter_map(|window| window.root.as_mut()).for_each(|root| bring(root, tile));
        Ok(())
    }

    fn enlarge(&mut self, tile: TileNumber) -> Result<(), TilesError> {
        if !self.all().contains(&tile) {
            return Err(TilesError::UnknownTile);
        }
        let mut roots = self.windows.iter_mut().filter_map(|window| window.root.as_mut());
        roots.find(|root| root.holds(tile)).ok_or(TilesError::TakesNoOther)?.enlarge(tile);
        Ok(())
    }

    fn pop_out(&mut self, tile: TileNumber) -> Result<(), TilesError> {
        if !self.all().contains(&tile) {
            return Err(TilesError::UnknownTile);
        }
        if self.windows.iter().any(|window| window.alone == Some(tile)) {
            return Ok(());
        }
        let last = self.windows.iter().map(|window| window.number.0).max().unwrap_or(WindowNumber::MAIN.0);
        self.take_out(tile);
        let number = WindowNumber(last.saturating_add(1));
        self.windows.push(TileWindow { alone: Some(tile), ..TileWindow::empty(number) });
        Ok(())
    }

    /// The desk as it was `before`, of the tiles open now: one closed since is left out, and one opened since stays as a
    /// tab of the window it is in.
    pub fn put_back(&self, mut before: Self) -> Self {
        let (open, had) = (self.all(), before.all());
        for gone in had.iter().filter(|tile| !open.contains(tile)) {
            before.take_out(*gone);
        }
        for new in open.into_iter().filter(|tile| !had.contains(tile)) {
            before.add(new);
        }
        before
    }

    /// Adds `tile`, which the desk has not, to the tabs of the main window's last tile.
    fn add(&mut self, tile: TileNumber) {
        let main = self.windows.iter_mut().find(|window| window.number == WindowNumber::MAIN);
        let Some(main) = main else {
            let main = TileWindow {
                root: Some(Node::one(tile)),
                ..TileWindow::empty(WindowNumber::MAIN)
            };
            self.windows.insert(0, main);
            return;
        };
        match main.root.as_mut().and_then(|root| Some((root.tiles().last().copied()?, root))) {
            Some((last, root)) => {
                root.put_tab(tile, last);
                // it came later: what was in front stays there
                root.put_behind(tile, last);
            }
            None => main.root = Some(Node::one(tile)),
        }
    }
}

impl Node {
    /// Takes `tile` out of the front of its tabs again, for `last` beside it.
    fn put_behind(&mut self, tile: TileNumber, last: TileNumber) {
        match self {
            Self::Split { parts, .. } => parts.iter_mut().for_each(|part| part.node.put_behind(tile, last)),
            Self::Tabs { front, .. } if *front == Some(tile) => *front = Some(last),
            Self::Tabs { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests;
