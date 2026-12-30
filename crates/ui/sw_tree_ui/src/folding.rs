//! Expand all and collapse all: of the whole tree from the header, of one trait with everything below it from the
//! trait's header. Each trait's fold is kept under the view's base id and its path, so a fold is set for traits not
//! drawn yet. The walk reads no array from the device: it takes the elements the view knows, at most [FOLDED_MAX].

use crate::state::Places;
use egui::collapsing_header::CollapsingState;
use egui::{Context, Id};
use sw_tree::{Path, Piece};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiLevelOwned};

/// Most traits one expand or collapse sets.
pub(crate) const FOLDED_MAX: usize = 1_024;

/// The id of the fold of the trait at `path` in the view of `base`.
pub(crate) fn id(base: Id, path: &Path) -> Id {
    base.with(("device-api", path))
}

/// The id of the fold of the device's slot `name` in the view of `base`.
pub(crate) fn slot(base: Id, name: &str) -> Id {
    base.with(("device-slot", name))
}

/// Opens (`open`) or folds the header whose fold is kept under `id`.
pub(crate) fn set(ctx: &Context, id: Id, open: bool) {
    let mut state = CollapsingState::load_with_default_open(ctx, id, open);
    state.set_open(open);
    state.store(ctx);
}

/// What a walk reads and how far it may go.
struct Walk<'a> {
    ctx: &'a Context,
    base: Id,
    model: &'a ApiBundleOwned,
    places: &'a Places,
    open: bool,
    left: usize,
}

/// Opens (`open`) or folds the trait at `at`, the root for the whole tree, and every trait below it the view knows.
/// Answers how many it set.
pub(crate) fn fold(ctx: &Context, base: Id, model: &ApiBundleOwned, places: &Places, at: &Path, open: bool) -> usize {
    let Some(level) = level_at(model, at) else { return 0 };
    let mut walk = Walk { ctx, base, model, places, open, left: FOLDED_MAX };
    if *at != Path::root() {
        walk.set(at);
    }
    walk.level(level, at);
    FOLDED_MAX - walk.left
}

impl Walk<'_> {
    fn set(&mut self, path: &Path) {
        let Some(left) = self.left.checked_sub(1) else { return };
        self.left = left;
        set(self.ctx, id(self.base, path), self.open);
    }

    fn level(&mut self, level: &ApiLevelOwned, at: &Path) {
        for item in level.items.iter().filter(|item| matches!(item.kind, ApiItemKindOwned::Trait { .. })) {
            let Ok(inner) = item.get_as_level(self.model) else { continue };
            let path = at.item(item.id.0);
            let places = if item.is_array() {
                elements(self.places, &path)
            } else {
                vec![path]
            };
            for place in places {
                if self.left == 0 {
                    return;
                }
                self.set(&place);
                self.level(inner, &place);
            }
        }
    }
}

/// The elements of the array at `path` the view knows: its valid indices once read, the one chosen, else the first.
fn elements(places: &Places, path: &Path) -> Vec<Path> {
    let mut indices = places.indices(path).map(<[u32]>::to_vec).unwrap_or_default();
    if let Some(current) = places.get(path).and_then(|place| place.current) {
        indices.push(current);
    }
    if indices.is_empty() {
        indices.push(0);
    }
    indices.sort_unstable();
    indices.dedup();
    indices.into_iter().map(|index| path.index(index)).collect()
}

/// The level of the trait at `path` in `model`, the root's for the root.
fn level_at<'m>(model: &'m ApiBundleOwned, path: &Path) -> Option<&'m ApiLevelOwned> {
    let mut level = &model.root;
    for piece in path.pieces() {
        if let Piece::Item(id) = *piece {
            let item = level.items.iter().find(|item| item.id.0 == id)?;
            level = item.get_as_level(model).ok()?;
        }
    }
    Some(level)
}

/// Whether the trait `level` holds a trait: only then does "all below" fold more than its own header.
pub(crate) fn has_traits(level: &ApiLevelOwned) -> bool {
    level.items.iter().any(|item| matches!(item.kind, ApiItemKindOwned::Trait { .. }))
}
