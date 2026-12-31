//! What a tile is called outside its window: a number that is its own as long as the app runs, and the widget of the layout
//! it shows (PLAT-9).
//!
//! The app builds a widget the layout gained and opens it, in another window on that one's thread: until the tile is drawn
//! first, only the place of the widget in memory tells it. A saved arrangement brings a tile of its own for a widget of
//! the layout: that one is known by what it shows.

use std::collections::{BTreeMap, BTreeSet};
use sw_api::sw_api_types::{TileNumber, WidgetRefOwned};
use sw_api::sw_layouts_api::LAYOUT_WIDGETS_MAX;
use sw_panels::Opener;
use ve_app::TileKey;
use ve_app::prelude::Widget;
use ww_si::Millis;

/// Most tiles that keep their number; past it the ones closed longest ago are forgotten.
const NUMBERS_MAX: usize = 4_096;

/// Longest a widget built for the layout is waited for to be drawn; then a tile that shows the same is it.
const OPENING_MAX: Millis<u32> = Millis::new(2_000);

/// A widget built for the layout and not drawn yet.
struct Opening {
    widget: WidgetRefOwned,
    /// Where it is held in memory.
    held: usize,
    /// The name its kind is saved by.
    kind: &'static str,
    /// When it was built, by the clock of all windows.
    at: f64,
}

/// The names of the tiles.
#[derive(Default)]
pub(super) struct Names {
    numbers: BTreeMap<TileKey, TileNumber>,
    last: u32,
    /// The widgets of the current layout.
    layout: Vec<WidgetRefOwned>,
    opening: Vec<Opening>,
    /// The widget of the layout in each tile that shows one.
    shows: BTreeMap<TileKey, WidgetRefOwned>,
    /// The widgets each tile was looked at for and does not show.
    others: BTreeMap<TileKey, Vec<WidgetRefOwned>>,
}

impl Names {
    /// The number of `tile`: a new one gets the next, and that of a closed one is not used again. `open` are those open now.
    pub(super) fn number(&mut self, tile: TileKey, open: &BTreeSet<TileKey>) -> TileNumber {
        if let Some(number) = self.numbers.get(&tile) {
            return *number;
        }
        self.last = self.last.checked_add(1).expect("no person opens four billion tiles");
        let number = TileNumber(self.last);
        self.numbers.insert(tile, number);
        if self.numbers.len() > NUMBERS_MAX {
            // half goes, so this is rare
            let mut closed: Vec<_> = self.numbers.iter().filter(|(key, _)| **key != tile && !open.contains(key)).collect();
            closed.sort_by_key(|(_, number)| **number);
            let oldest: Vec<TileKey> = closed.into_iter().take(NUMBERS_MAX / 2).map(|(key, _)| *key).collect();
            for key in oldest {
                self.numbers.remove(&key);
            }
        }
        number
    }

    pub(super) fn known(&self, tile: TileKey) -> Option<TileNumber> {
        self.numbers.get(&tile).copied()
    }

    pub(super) fn tile(&self, number: TileNumber) -> Option<TileKey> {
        self.numbers.iter().find(|(_, known)| **known == number).map(|(key, _)| *key)
    }

    /// Notes that `tile`, the widget `widget` of the layout, was built and opens from `at` on.
    pub(super) fn opens(&mut self, tile: &dyn Widget, widget: WidgetRefOwned, at: f64) {
        let held = sw_panels::tile::held(tile);
        // the place of one closed since is free for another
        self.opening.retain(|opening| opening.held != held && opening.widget != widget);
        if self.opening.len() < LAYOUT_WIDGETS_MAX {
            self.opening.push(Opening { widget, held, kind: tile.typetag_name(), at });
        }
    }

    /// Notes the widgets of the current layout.
    pub(super) fn set_layout(&mut self, layout: &[WidgetRefOwned]) {
        if self.layout != layout {
            layout.clone_into(&mut self.layout);
            self.others.clear();
        }
    }

    /// Finds the tile `tile`, a widget of `kind` held at `held`, among those that open.
    pub(super) fn draws(&mut self, tile: TileKey, (held, kind): (usize, &str)) {
        let opening = self.opening.iter().position(|opening| opening.held == held && opening.kind == kind);
        if let Some(opening) = opening {
            let Opening { widget, .. } = self.opening.swap_remove(opening);
            self.shows.insert(tile, widget);
        }
    }

    /// The widget of the layout that `tile` shows.
    pub(super) fn widget(&self, tile: TileKey) -> Option<&WidgetRefOwned> {
        self.shows.get(&tile).filter(|widget| self.layout.contains(widget))
    }

    /// Where the tile of `widget` is held that was built and is not drawn yet.
    pub(super) fn opening(&self, widget: &WidgetRefOwned) -> Option<usize> {
        self.opening.iter().find(|opening| opening.widget == *widget).map(|opening| opening.held)
    }

    /// The widget of the layout that was built, is held at `held` and is not drawn yet.
    pub(super) fn opening_at(&self, held: usize) -> Option<&WidgetRefOwned> {
        self.opening.iter().find(|opening| opening.held == held).map(|opening| &opening.widget)
    }

    /// The widgets of the layout that no tile among `open` shows and none opens for at `now`, to look for in the tiles.
    pub(super) fn missing(&mut self, open: &BTreeSet<TileKey>, now: f64) -> Vec<WidgetRefOwned> {
        let since = now - std::time::Duration::from(OPENING_MAX).as_secs_f64();
        self.opening.retain(|opening| opening.at >= since);
        self.shows.retain(|tile, _| open.contains(tile));
        self.others.retain(|tile, _| open.contains(tile));
        let is_shown = |widget: &&WidgetRefOwned| self.shows.values().any(|shown| shown == *widget) || self.opening(widget).is_some();
        self.layout.iter().filter(|widget| !is_shown(widget)).cloned().collect()
    }

    /// Of `missing`, those `tile` was not looked at for yet; none for one that shows a widget of the layout.
    fn to_look<'a>(&self, tile: TileKey, missing: &'a [WidgetRefOwned]) -> Vec<&'a WidgetRefOwned> {
        if self.widget(tile).is_some() {
            return Vec::new();
        }
        let others = self.others.get(&tile);
        missing.iter().filter(|widget| others.is_none_or(|others| !others.contains(widget))).collect()
    }

    /// Notes what a look at `tile`, whose widget is `held`, found: whether it shows each of the widgets `looked` at.
    pub(super) fn look(&mut self, tile: TileKey, held: &dyn Widget, missing: &mut Vec<WidgetRefOwned>) {
        let looked: Vec<WidgetRefOwned> = self.to_look(tile, missing).into_iter().cloned().collect();
        for widget in looked {
            if Opener::is_shown_as(&widget, held) {
                missing.retain(|other| *other != widget);
                self.shows.insert(tile, widget);
                return;
            }
            self.others.entry(tile).or_default().push(widget);
        }
    }
}
