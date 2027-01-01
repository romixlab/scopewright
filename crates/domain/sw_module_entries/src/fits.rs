//! What a place of an entry fits: the track of a lane, the columns of a table, the API of a device.

use eventfull_module_api::{ColumnOwned, Element, FitsOwned, ItemTypeOwned, PlaceOwned};
use ww_tape::{ElementDesc, ItemsOwned, TrackDefOwned, TrackKindOwned, TypeRefOwned};

/// The columns of a table, each with its name and its unit; the unit is empty for a column without one.
pub type Columns<'c> = &'c [(&'c str, &'c str)];

/// Whether one of `fits` names the track of the definition `def`; an empty list names every one.
pub(crate) fn takes_track(fits: &[FitsOwned], def: &TrackDefOwned) -> bool {
    fits.is_empty()
        || fits.iter().any(|fits| match (fits, &def.kind) {
            (FitsOwned::Events { types }, TrackKindOwned::Events(_)) => {
                types.is_empty() || item_type(&def.items).is_some_and(|item| types.iter().any(|ty| is_type(ty, item)))
            }
            (FitsOwned::Series { elements }, TrackKindOwned::Series(_)) => elements.is_empty() || takes_element(elements, &def.items),
            _ => false,
        })
}

/// Whether the numbers `items` are of one of `elements`.
fn takes_element(elements: &[Element], items: &ItemsOwned) -> bool {
    let ItemsOwned::Numbers { element: held, .. } = items else {
        return false;
    };
    let mut known = elements.iter().filter_map(|element| described(*element));
    known.any(|element| element == *held)
}

/// The element of the numbers `items`, as an entry names it; `None` for other items and for one that no entry can name.
pub(crate) fn element_of(items: &ItemsOwned) -> Option<Element> {
    let ItemsOwned::Numbers { element: held, .. } = items else {
        return None;
    };
    ELEMENTS.into_iter().find(|(_, known)| ElementDesc::of(*known) == *held).map(|(named, _)| named)
}

/// The type of the items of a track, where it names one.
pub(crate) const fn item_type(items: &ItemsOwned) -> Option<&TypeRefOwned> {
    match items {
        ItemsOwned::ShrinkWrap(ty) => Some(ty),
        ItemsOwned::WireWeaver { item, .. } => item.as_ref(),
        _ => None,
    }
}

/// Whether `ty` is the type `held`, on the same wire line. A track that states no line is only known by the name.
fn is_type(ty: &ItemTypeOwned, held: &TypeRefOwned) -> bool {
    let is_line = held.wire.as_ref().is_none_or(|wire| wire.same_line(&ty.wire));
    is_line && ty.crate_id == held.krate.crate_id && ty.path == held.path
}

/// Each element an entry can name, as a track describes it.
const ELEMENTS: [(Element, ww_tape::Element); 13] = [
    (Element::I8, ww_tape::Element::I8),
    (Element::I16, ww_tape::Element::I16),
    (Element::I32, ww_tape::Element::I32),
    (Element::I64, ww_tape::Element::I64),
    (Element::U8, ww_tape::Element::U8),
    (Element::U16, ww_tape::Element::U16),
    (Element::U32, ww_tape::Element::U32),
    (Element::U64, ww_tape::Element::U64),
    (Element::F32, ww_tape::Element::F32),
    (Element::F64, ww_tape::Element::F64),
    (Element::ComplexI16, ww_tape::Element::ComplexI16),
    (Element::ComplexF32, ww_tape::Element::ComplexF32),
    (Element::Bool, ww_tape::Element::Bool),
];

/// `element` as a track describes it; `None` for one that only a newer app knows.
fn described(element: Element) -> Option<ElementDesc> {
    let (_, held) = ELEMENTS.into_iter().find(|(named, _)| *named == element)?;
    Some(ElementDesc::of(held))
}

/// Whether a table with the columns `held` has all of `wanted`.
pub(crate) fn has_columns(wanted: &[ColumnOwned], held: Columns<'_>) -> bool {
    let has = |wanted: &ColumnOwned| held.iter().any(|(name, unit)| *name == wanted.name && *unit == wanted.unit);
    wanted.iter().all(has)
}

/// What fits at `place`, a line each, for one who reads the list; none for everything.
pub(crate) fn said(place: &PlaceOwned) -> Vec<String> {
    match place {
        PlaceOwned::Lane { fits } | PlaceOwned::Selection { fits } => fits.iter().flat_map(tracks).collect(),
        PlaceOwned::Table { columns } => columns.iter().map(column).collect(),
        PlaceOwned::Device { api, wire } => vec![format!("{api} {wire}")],
        PlaceOwned::Modules | PlaceOwned::Newer(_) => Vec::new(),
    }
}

fn tracks(fits: &FitsOwned) -> Vec<String> {
    match fits {
        FitsOwned::Events { types } if types.is_empty() => vec!["events of any type".to_owned()],
        FitsOwned::Events { types } => types.iter().map(|ty| format!("events of {}::{} {}", ty.crate_id, ty.path, ty.wire)).collect(),
        FitsOwned::Series { elements } if elements.is_empty() => vec!["samples of any kind".to_owned()],
        FitsOwned::Series { elements } => elements.iter().map(|element| format!("samples of {element:?}")).collect(),
        FitsOwned::Newer(_) => vec!["tracks of a kind newer than the app".to_owned()],
    }
}

fn column(column: &ColumnOwned) -> String {
    if column.unit.is_empty() {
        format!("the column {}", column.name)
    } else {
        format!("the column {} in {}", column.name, column.unit)
    }
}
