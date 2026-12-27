//! What floats over a window and belongs to a tile not everybody sees: the link card of a terminal lies beyond the terminal, so a
//! picture that greys the tile alone would show it. egui says nothing of whose a card is; the tiles do ([`ve_picture::Float`]).

use eframe::egui::{Id, LayerId, Rect};
use ve_picture::{Float, Shot};

use crate::scene::Tile;

/// The tiles drawn in a window, for telling what those floated that the viewer does not see.
#[derive(Clone, Default)]
pub(crate) struct Floats {
    /// The layers the tiles are on: one that floats itself is greyed by its place.
    layers: Vec<LayerId>,
    seen: Vec<Id>,
    private: Vec<Id>,
}

impl Floats {
    /// Of the `tiles` of one window, those `sees` says no to being private.
    pub(crate) fn of<'a>(tiles: impl Iterator<Item = &'a Tile>, sees: impl Fn(&Tile) -> bool) -> Self {
        let mut all = Self::default();
        for (tile, place) in tiles.filter_map(|tile| Some((tile, tile.place?))) {
            all.layers.push(place.layer);
            let roots = if sees(tile) { &mut all.seen } else { &mut all.private };
            roots.push(place.root);
        }
        all
    }

    /// Takes in those of another pass of the window: a tile that was private in either is.
    pub(crate) fn join(&mut self, other: &Self) {
        let add = |all: &mut Vec<Id>, new: &[Id]| all.extend(new.iter().filter(|id| !all.contains(id)).copied().collect::<Vec<_>>());
        add(&mut self.seen, &other.seen);
        add(&mut self.private, &other.private);
        let layers = other.layers.iter().filter(|layer| !self.layers.contains(layer));
        self.layers.extend(layers.copied().collect::<Vec<_>>());
    }

    /// The rectangles on `shot` the viewer does not see, each with the tile it is of. What nobody owns counts as private while
    /// any private tile is in the window: it may tell of that one.
    pub(crate) fn private(&self, shot: &Shot) -> Vec<(Rect, Option<Id>)> {
        self.among(&shot.floats())
    }

    fn among(&self, floats: &[Float]) -> Vec<(Rect, Option<Id>)> {
        if self.private.is_empty() {
            return Vec::new();
        }
        let own = floats.iter().filter(|float| float.rect.is_positive() && !self.layers.contains(&float.layer));
        let is_seen = |id: &Id| self.seen.contains(id) && !self.private.contains(id);
        let hidden = own.filter(|float| !float.owner.as_ref().is_some_and(is_seen));
        hidden.map(|float| (float.rect, float.owner.filter(|id| self.private.contains(id)))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Order, pos2, vec2};

    fn float(name: &str, owner: Option<&str>) -> Float {
        Float {
            layer: LayerId::new(Order::Foreground, Id::new(name)),
            rect: Rect::from_min_size(pos2(1.0, 1.0), vec2(5.0, 5.0)),
            owner: owner.map(Id::new),
        }
    }

    fn floats(seen: &[&str], private: &[&str]) -> Floats {
        let ids = |names: &[&str]| names.iter().map(Id::new).collect();
        Floats {
            layers: vec![float("tile", None).layer],
            seen: ids(seen),
            private: ids(private),
        }
    }

    fn owners(floats: &Floats, all: &[Float]) -> Vec<Option<Id>> {
        floats.among(all).into_iter().map(|(_, owner)| owner).collect()
    }

    #[test]
    fn the_card_of_a_private_tile_and_what_nobody_owns_are_private() {
        let all = [
            float("a", Some("seen")),
            float("b", Some("private")),
            float("c", None),
            float("d", Some("other")),
            float("tile", None),
        ];
        let floats = floats(&["seen"], &["private"]);
        assert_eq!(owners(&floats, &all), [Some(Id::new("private")), None, None]);
    }

    #[test]
    fn without_a_private_tile_all_is_seen() {
        assert_eq!(owners(&floats(&["seen"], &[]), &[float("a", None), float("b", Some("seen"))]), []);
    }

    #[test]
    fn a_tile_private_in_one_pass_is_so_in_all() {
        let mut joined = floats(&["tile a"], &[]);
        joined.join(&floats(&[], &["tile a"]));
        assert_eq!(owners(&joined, &[float("a", Some("tile a"))]), [Some(Id::new("tile a"))]);
    }
}
