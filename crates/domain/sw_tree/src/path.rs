//! Where an item sits in a device's API: the ids of the items from the root, with an index after each array.
//!
//! A [Path] is what a request names on the wire ([Path::wire]); its text by name, `bank[0].enabled`, is what a
//! layout and an agent name ([Path::named], [Path::parse]).

use crate::hole::{Hole, hole_of};
use core::fmt;
use wire_weaver::by_path::item_at;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned};

/// One step of a [Path].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Piece {
    /// The item of this id in its level.
    Item(u32),
    /// The element of this index of the array item before it.
    Index(u32),
}

/// An item of a device's API, or an element of an array item: the root's path is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Path(Vec<Piece>);

/// Why a path's text names no item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathError {
    /// No item of the level has this name.
    NoItem(String),
    /// An index after an item that is no array: `plug[0]`.
    NotArray(String),
    /// A name after an item that is no trait: "plug.vbus.x".
    NotTrait(String),
    /// The index is no number: `bank[x]`.
    BadIndex(String),
    /// The path goes on into a part this app does not know the definition of.
    Hole(Hole),
    /// The path does not fit the model it was read against.
    Model(String),
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoItem(name) => write!(f, "the API has no item `{name}` there"),
            Self::NotArray(name) => write!(f, "`{name}` is no array, so it takes no index"),
            Self::NotTrait(name) => write!(f, "`{name}` holds no items"),
            Self::BadIndex(text) => write!(f, "`{text}` is no array index"),
            Self::Hole(hole) => hole.fmt(f),
            Self::Model(why) => write!(f, "the path does not fit the API: {why}"),
        }
    }
}

impl core::error::Error for PathError {}

impl Path {
    /// The root of the API.
    pub fn root() -> Self {
        Self::default()
    }

    /// Its steps.
    pub fn pieces(&self) -> &[Piece] {
        &self.0
    }

    /// The item `id` of the level this path reaches.
    #[must_use]
    pub fn item(&self, id: u32) -> Self {
        self.with(Piece::Item(id))
    }

    /// The element `index` of the array this path names.
    #[must_use]
    // spirit-level: allow(exact-units-plain-number) the index of a wire_weaver resource array, a plain u32 on the wire
    pub fn index(&self, index: u32) -> Self {
        self.with(Piece::Index(index))
    }

    fn with(&self, piece: Piece) -> Self {
        let mut pieces = self.0.clone();
        pieces.push(piece);
        Self(pieces)
    }

    /// The path without its last step: an array element's array.
    pub fn parent(&self) -> Option<Self> {
        let (_, parent) = self.0.split_last()?;
        Some(Self(parent.to_vec()))
    }

    /// Whether it names an element of an array.
    pub fn is_element(&self) -> bool {
        matches!(self.0.last(), Some(Piece::Index(_)))
    }

    /// Whether `self` lies inside `outer`, and is not `outer` itself.
    pub fn is_inside(&self, outer: &Self) -> bool {
        self.0.len() > outer.0.len() && self.0.starts_with(&outer.0)
    }

    /// The path a request names: each id and index in order.
    pub fn wire(&self) -> Vec<u32> {
        self.0
            .iter()
            .map(|piece| match *piece {
                Piece::Item(id) | Piece::Index(id) => id,
            })
            .collect()
    }

    /// The ids of the items alone, as the model finds an item by.
    pub fn ids(&self) -> Vec<u32> {
        self.0
            .iter()
            .filter_map(|piece| if let Piece::Item(id) = piece { Some(*id) } else { None })
            .collect()
    }

    /// Its text by name in `model`: `bank[0].enabled`; the root's is empty.
    ///
    /// # Errors
    ///
    /// [PathError] when an id is not in `model`.
    pub fn named(&self, model: &ApiBundleOwned) -> Result<String, PathError> {
        let mut inside = Inside::Level(&model.root);
        let mut text = String::new();
        for piece in &self.0 {
            match *piece {
                Piece::Item(id) => {
                    let level = inside.level(model, &id.to_string())?;
                    let item = level.items.iter().find(|item| item.id.0 == id).ok_or_else(|| PathError::NoItem(id.to_string()))?;
                    if !text.is_empty() {
                        text.push('.');
                    }
                    text.push_str(&item.ident);
                    inside = Inside::Item(item);
                }
                Piece::Index(index) => text.push_str(&format!("[{index}]")),
            }
        }
        Ok(text)
    }

    /// The path the text `named` names in `model`, as [Self::named] writes it.
    ///
    /// # Errors
    ///
    /// [PathError] when no item has a name of it, or an index follows an item that is no array.
    pub fn parse(named: &str, model: &ApiBundleOwned) -> Result<Self, PathError> {
        let mut path = Self::root();
        let mut inside = Inside::Level(&model.root);
        for segment in named.split('.').filter(|segment| !segment.is_empty()) {
            let (name, index) = split_index(segment)?;
            let item = find(inside.level(model, segment)?, name)?;
            path = path.item(item.id.0);
            if let Some(index) = index {
                if !item.is_array() {
                    return Err(PathError::NotArray(name.to_owned()));
                }
                path = path.index(index);
            }
            inside = Inside::Item(item);
        }
        Ok(path)
    }

    /// Splits the text `named` into the item it names in `model`, and the field of its value where it goes on into it:
    /// `meter.reading.current` into `meter.reading` and `current`. A text that reaches no item with a value comes back whole.
    pub fn split_value<'n>(named: &'n str, model: &ApiBundleOwned) -> (&'n str, Option<&'n str>) {
        let mut at = named;
        loop {
            if let Ok(path) = Self::parse(at, model) {
                let kind = item_at(model, &path.wire()).map(|item| &item.kind);
                let has_value = matches!(kind, Some(ApiItemKindOwned::Property { .. } | ApiItemKindOwned::Stream { .. }));
                let field = named.get(at.len()..).and_then(|rest| rest.strip_prefix('.')).filter(|_| has_value);
                return field.map_or((named, None), |field| (at, Some(field)));
            }
            match at.rsplit_once('.') {
                Some((outer, _)) => at = outer,
                None => return (named, None),
            }
        }
    }
}

/// Where a walk along a path stands. The level inside an item is looked up only when the path goes on, so that a path
/// may end at a hole.
enum Inside<'a> {
    Level(&'a ApiLevelOwned),
    Item(&'a ApiItemOwned),
}

impl<'a> Inside<'a> {
    /// The level here, in which `next` is looked for.
    fn level(&self, model: &'a ApiBundleOwned, next: &str) -> Result<&'a ApiLevelOwned, PathError> {
        let item = match self {
            Self::Level(level) => return Ok(level),
            Self::Item(item) => item,
        };
        if !matches!(item.kind, ApiItemKindOwned::Trait { .. }) {
            return Err(PathError::NotTrait(next.to_owned()));
        }
        if let Some(hole) = hole_of(item, model) {
            return Err(PathError::Hole(hole));
        }
        item.get_as_level(model).map_err(|error| PathError::Model(error.to_string()))
    }
}

/// The item `name` of `level`.
fn find<'a>(level: &'a ApiLevelOwned, name: &str) -> Result<&'a ApiItemOwned, PathError> {
    level.items.iter().find(|item| item.ident == name).ok_or_else(|| PathError::NoItem(name.to_owned()))
}

/// `bank[2]` as its name and index.
fn split_index(segment: &str) -> Result<(&str, Option<u32>), PathError> {
    let Some((name, rest)) = segment.split_once('[') else {
        return Ok((segment, None));
    };
    let index = rest.strip_suffix(']').and_then(|digits| digits.parse().ok());
    let index = index.ok_or_else(|| PathError::BadIndex(segment.to_owned()))?;
    Ok((name, Some(index)))
}

/// The ids and indices with slashes, `1/[0]/0`, as the item's tooltip shows them.
impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (at, piece) in self.0.iter().enumerate() {
            if at > 0 {
                f.write_str("/")?;
            }
            match piece {
                Piece::Item(id) => write!(f, "{id}")?,
                Piece::Index(index) => write!(f, "[{index}]")?,
            }
        }
        Ok(())
    }
}

/// Which way a step through an array's indices goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
    /// To the next lower index.
    Lower,
    /// To the next higher index.
    Higher,
}

/// The valid index next to `current` toward `toward`, from `valid` in ascending order; `current` itself need not be
/// valid.
pub fn adjacent(current: u32, valid: &[u32], toward: Toward) -> Option<u32> {
    let at = valid.binary_search(&current);
    let next = match (at, toward) {
        (Ok(at), Toward::Higher) => at.checked_add(1)?,
        (Ok(at) | Err(at), Toward::Lower) => at.checked_sub(1)?,
        (Err(at), Toward::Higher) => at,
    };
    valid.get(next).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_valid_index_is_found_either_way() {
        use Toward::{Higher, Lower};
        assert_eq!(adjacent(0, &[0, 1, 2, 3], Higher), Some(1));
        assert_eq!(adjacent(0, &[0, 1, 2, 3], Lower), None);
        assert_eq!(adjacent(1, &[0, 1, 2, 3], Higher), Some(2));
        assert_eq!(adjacent(1, &[0, 1, 2, 3], Lower), Some(0));
        assert_eq!(adjacent(3, &[0, 1, 2, 3], Higher), None);
        assert_eq!(adjacent(3, &[0, 1, 2, 3], Lower), Some(2));
        assert_eq!(adjacent(2, &[0, 1, 5, 6], Higher), Some(5), "from an index that is not valid");
        assert_eq!(adjacent(2, &[0, 1, 5, 6], Lower), Some(1));
        assert_eq!(adjacent(4, &[], Lower), None);
    }

    #[test]
    fn a_path_knows_its_steps() {
        let element = Path::root().item(1).index(0);
        let enabled = element.item(0);
        assert_eq!(enabled.wire(), [1, 0, 0]);
        assert_eq!(enabled.ids(), [1, 0]);
        assert_eq!(enabled.to_string(), "1/[0]/0");
        assert!(element.is_element() && !enabled.is_element());
        assert_eq!(element.parent(), Some(Path::root().item(1)));
        assert!(enabled.is_inside(&element) && !element.is_inside(&element));
        assert_eq!(Path::root().parent(), None);
    }
}
