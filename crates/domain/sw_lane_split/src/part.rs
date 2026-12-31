//! The parts a type is split into, a lane each.

use ww_self::TypeOwned;

/// One part of an item, a lane of its own.
#[derive(Clone, Debug)]
pub struct Part {
    /// Its names from the item down, joined by dots: `drive.Speed.rpm`, `cells.0`. Empty for an item that is the value
    /// itself.
    pub path: String,
    /// What the type's description says of it; empty where it says nothing.
    pub about: String,
    /// What its lane shows.
    pub kind: Kind,
    /// The unit of a number, empty for a plain one and for every other kind.
    pub unit: String,
    /// The way to it from an item's value.
    pub(crate) steps: Vec<Step>,
    pub(crate) ty: TypeOwned,
}

/// What the lane of a part shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A graph that the timeline draws itself: a number that every item has at the same place.
    Graph,
    /// A graph of a number that only some items have.
    Number,
    /// The name of an enum's variant, or whether a bool is set, held until the next item.
    State,
    /// A text that only some items have, or one place of an array.
    Words,
    /// A mark at each item that is an error.
    Errors,
}

impl Kind {
    /// Whether the timeline draws the lane without this crate.
    pub fn is_graph(self) -> bool {
        self == Self::Graph
    }
}

/// A part of the type that gets no lane. It still shows in the card over an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    /// Its path, as [Part::path].
    pub path: String,
    /// Why it has no lane.
    pub why: Why,
}

/// Why a part has no lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Why {
    /// It is nested deeper than [DEPTH_MAX](crate::DEPTH_MAX).
    TooDeep,
    /// The type has more parts than [PARTS_MAX](crate::PARTS_MAX).
    TooMany,
    /// It is a list, or an array of more than [ARRAY_PLACES_MAX](crate::ARRAY_PLACES_MAX) places.
    Long,
    /// Its type has no lane that shows it, or the file does not define it.
    NoLane,
}

impl Why {
    /// The reason as people read it, after the path.
    pub fn words(self) -> &'static str {
        match self {
            Self::TooDeep => "is nested too deep for a lane of its own",
            Self::TooMany => "is past the most lanes one track gets",
            Self::Long => "is a list, or an array too long for a lane per place",
            Self::NoLane => "is of a type that no lane shows",
        }
    }
}

/// A step into a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Into the field of this name.
    Named(String),
    /// Into the field or place at this index.
    At(usize),
    /// Stays in an enum that is of this variant.
    Variant(String),
    /// Into a result that is good.
    Ok,
    /// Into a result that is an error.
    Err,
}
