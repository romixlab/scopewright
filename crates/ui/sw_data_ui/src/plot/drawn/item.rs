//! One of the things drawn, whichever kind it is, and what may be done to the whole of them.

use super::Drawn;
use eventfull_table_api::{Breach, DrawnBand, Region};

/// What is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Place,
    Region,
    Band,
}

/// A number of an item that a field shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Field {
    Place,
    From,
    To,
    Middle,
    Width,
    Height,
}

/// One place, region or band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Item {
    Place(f64),
    Region(Region),
    Band(DrawnBand),
}

impl Kind {
    /// `region`.
    pub(super) const fn one(self) -> &'static str {
        match self {
            Self::Place => "place",
            Self::Region => "region",
            Self::Band => "band",
        }
    }

    /// `regions`.
    pub(super) const fn many(self) -> &'static str {
        match self {
            Self::Place => "places",
            Self::Region => "regions",
            Self::Band => "bands",
        }
    }

    /// The numbers an item of this kind has, in the order of their fields.
    pub(super) const fn fields(self) -> &'static [Field] {
        match self {
            Self::Place => &[Field::Place],
            Self::Region => &[Field::From, Field::To],
            Self::Band => &[Field::Middle, Field::Width, Field::Height],
        }
    }
}

impl Field {
    /// What stands before the field.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Place => "Place",
            Self::From => "From",
            Self::To => "To",
            Self::Middle => "Middle",
            Self::Width => "Width",
            Self::Height => "Height",
        }
    }
}

impl Item {
    /// Whether its numbers are finite and in order, as the contract asks.
    pub(super) fn is_right(self) -> bool {
        match self {
            Self::Place(place) => place.is_finite(),
            Self::Region(region) => region.is_right(),
            Self::Band(band) => {
                let is_wide = band.width.is_finite() && band.width > 0.0;
                band.place.is_finite() && is_wide && band.height.is_none_or(f64::is_finite)
            }
        }
    }

    /// The number in `field`; `None` where it has no such one, or a band's height is found by itself.
    pub(super) fn get(self, field: Field) -> Option<f64> {
        match (self, field) {
            (Self::Place(place), Field::Place) => Some(place),
            (Self::Region(region), Field::From) => Some(region.from),
            (Self::Region(region), Field::To) => Some(region.to),
            (Self::Band(band), Field::Middle) => Some(band.place),
            (Self::Band(band), Field::Width) => Some(band.width),
            (Self::Band(band), Field::Height) => band.height,
            _ => None,
        }
    }

    /// The item with `value` in `field`. An end of a region goes no further than the other end. `None` where the item
    /// would not be right.
    pub(super) fn with(self, field: Field, value: f64) -> Option<Self> {
        let item = match (self, field) {
            (Self::Place(_), Field::Place) => Self::Place(value),
            // `min` and `max` would hide what is not a number
            _ if !value.is_finite() => return None,
            (Self::Region(region), Field::From) => Self::Region(Region { from: value.min(region.to), ..region }),
            (Self::Region(region), Field::To) => Self::Region(Region { to: value.max(region.from), ..region }),
            (Self::Band(band), Field::Middle) => Self::Band(DrawnBand { place: value, ..band }),
            (Self::Band(band), Field::Width) => Self::Band(DrawnBand { width: value, ..band }),
            (Self::Band(band), Field::Height) => Self::Band(DrawnBand { height: Some(value), ..band }),
            _ => return None,
        };
        item.is_right().then_some(item)
    }

    /// A band whose height is `height`, `None` for one found by itself. `None` for what has no height.
    pub(super) fn with_height(self, height: Option<f64>) -> Option<Self> {
        let Self::Band(band) = self else {
            return None;
        };
        let item = Self::Band(DrawnBand { height, ..band });
        item.is_right().then_some(item)
    }
}

impl Drawn {
    /// What is drawn.
    pub(super) const fn kind(&self) -> Kind {
        match self {
            Self::Places(_) => Kind::Place,
            Self::Regions(_) => Kind::Region,
            Self::Bands(_) => Kind::Band,
        }
    }

    /// The one at `at`.
    pub(super) fn item(&self, at: usize) -> Option<Item> {
        match self {
            Self::Places(drawn) => drawn.places.get(at).copied().map(Item::Place),
            Self::Regions(drawn) => drawn.regions.get(at).copied().map(Item::Region),
            Self::Bands(drawn) => drawn.bands.get(at).copied().map(Item::Band),
        }
    }

    /// Each of them, in order.
    pub(super) fn items(&self) -> Vec<Item> {
        (0..self.len()).filter_map(|at| self.item(at)).collect()
    }

    /// Puts `item` in the place of the one at `at`; whether it is of this kind and there is one.
    pub(super) fn put(&mut self, at: usize, item: Item) -> bool {
        fn set<T>(all: &mut [T], at: usize, new: T) -> bool {
            all.get_mut(at).map(|old| *old = new).is_some()
        }
        match (self, item) {
            (Self::Places(drawn), Item::Place(place)) => set(&mut drawn.places, at, place),
            (Self::Regions(drawn), Item::Region(region)) => set(&mut drawn.regions, at, region),
            (Self::Bands(drawn), Item::Band(band)) => set(&mut drawn.bands, at, band),
            _ => false,
        }
    }

    /// Adds `item` after the others; whether it is of this kind. The first one gives them all the unit `unit`.
    pub(super) fn add(&mut self, item: Item, unit: &str) -> bool {
        let is_first = self.is_empty();
        let own = match (self, item) {
            (Self::Places(drawn), Item::Place(place)) => {
                drawn.places.push(place);
                &mut drawn.unit
            }
            (Self::Regions(drawn), Item::Region(region)) => {
                drawn.regions.push(region);
                &mut drawn.unit
            }
            (Self::Bands(drawn), Item::Band(band)) => {
                drawn.bands.push(band);
                &mut drawn.unit
            }
            _ => return false,
        };
        if is_first {
            unit.clone_into(own);
        }
        true
    }

    /// Takes the one at `at` out; whether there was one.
    pub(super) fn remove(&mut self, at: usize) -> bool {
        let is_there = at < self.len();
        if is_there {
            match self {
                Self::Places(drawn) => {
                    drawn.places.remove(at);
                }
                Self::Regions(drawn) => {
                    drawn.regions.remove(at);
                }
                Self::Bands(drawn) => {
                    drawn.bands.remove(at);
                }
            }
        }
        is_there
    }

    /// Takes all of them out.
    pub(super) fn clear(&mut self) {
        match self {
            Self::Places(drawn) => drawn.places.clear(),
            Self::Regions(drawn) => drawn.regions.clear(),
            Self::Bands(drawn) => drawn.bands.clear(),
        }
    }

    /// Whether the contract takes them on an axis in `unit`.
    pub(super) fn check(&self, unit: &str) -> Result<(), Breach> {
        match self {
            Self::Places(drawn) => drawn.check(unit),
            Self::Regions(drawn) => drawn.check(unit),
            Self::Bands(drawn) => drawn.check(unit),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_table_api::{DrawnBandsOwned, DrawnPlacesOwned, DrawnRegionsOwned};

    const REGION: Item = Item::Region(Region { from: 2.0, to: 4.0 });
    const BAND: Item = Item::Band(DrawnBand { place: 5.0, width: 2.0, height: None });

    #[test]
    fn an_end_of_a_region_stops_at_the_other() {
        assert_eq!(REGION.with(Field::From, 3.0), Some(Item::Region(Region { from: 3.0, to: 4.0 })));
        assert_eq!(REGION.with(Field::From, 9.0), Some(Item::Region(Region { from: 4.0, to: 4.0 })));
        assert_eq!(REGION.with(Field::To, -9.0), Some(Item::Region(Region { from: 2.0, to: 2.0 })));
    }

    #[test]
    fn no_field_takes_what_the_contract_refuses() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for (item, fields) in [
                (Item::Place(1.0), Kind::Place.fields()),
                (REGION, Kind::Region.fields()),
                (BAND, Kind::Band.fields()),
            ] {
                for &field in fields {
                    assert_eq!(item.with(field, value), None, "{field:?} takes {value}");
                }
            }
        }
        assert_eq!(BAND.with(Field::Width, 0.0), None);
        assert_eq!(BAND.with(Field::Width, -1.0), None);
        assert_eq!(BAND.with(Field::From, 1.0), None, "a band has no such field");
        assert_eq!(BAND.with_height(Some(f64::NAN)), None);
        assert_eq!(REGION.with_height(Some(1.0)), None);
    }

    #[test]
    fn a_height_is_given_and_found_by_itself_again() {
        assert_eq!(BAND.get(Field::Height), None);
        let high = BAND.with(Field::Height, 7.0).expect("a height");
        assert_eq!(high.get(Field::Height), Some(7.0));
        assert_eq!(high.with_height(None), Some(BAND));
    }

    #[test]
    fn the_first_one_gives_the_unit_and_a_later_one_keeps_it() {
        let mut drawn = Drawn::Places(DrawnPlacesOwned { unit: "mV".to_owned(), places: Vec::new() });
        assert!(drawn.add(Item::Place(1.0), "V"));
        assert_eq!(drawn.unit(), "V");
        assert!(drawn.add(Item::Place(2.0), "A"));
        assert_eq!(drawn.unit(), "V");
        assert!(drawn.check("V").is_ok());
        assert!(drawn.check("A").is_err());
    }

    #[test]
    fn each_kind_takes_its_own_items_alone() {
        let mut all = [
            (Drawn::Places(DrawnPlacesOwned::default()), Item::Place(1.0)),
            (Drawn::Regions(DrawnRegionsOwned::default()), REGION),
            (Drawn::Bands(DrawnBandsOwned::default()), BAND),
        ];
        let items = all.each_ref().map(|(_, item)| *item);
        for (drawn, own) in &mut all {
            for item in items {
                assert_eq!(drawn.add(item, ""), item == *own);
                assert_eq!(drawn.put(0, item), item == *own);
            }
            assert_eq!(drawn.items(), [*own]);
            assert!(!drawn.put(1, *own), "there is no second one");
            assert!(!drawn.remove(1));
            assert!(drawn.remove(0));
            assert!(drawn.is_empty());
        }
    }
}
