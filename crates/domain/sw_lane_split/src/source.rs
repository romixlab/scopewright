//! The type of a track's items, from the file of each run that shows.

use crate::number::has_unit_in_value;
use crate::part::{Kind, Part};
use crate::walk::Split;
use eventfull_core::{RunId, TrackId};
use eventfull_store::{Described, Store, StoreError, TrackFacts, TrackShape};
use eventfull_view::Texts;
use eventfull_view::decode::{Decoder, DecoderKind, Decoders, ItemType, NumberField, Tooltip, TrackDecoder};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use ww_self::{ApiBundleOwned, TypeOwned, ValueOwned};
use ww_tape::{ItemsOwned, TrackDefOwned};

/// The crate and the name a decoder of split numbers is found by, in a table of its own.
const NUMBERS: (&str, &str) = ("sw_lane_split", "Numbers");

/// The type of the items of one run, with the bundle that defines it.
#[derive(Clone, Debug)]
pub struct Typed {
    bundle: Arc<ApiBundleOwned>,
    ty: TypeOwned,
}

impl Typed {
    /// `ty`, a type of `bundle`.
    pub fn new(bundle: Arc<ApiBundleOwned>, ty: TypeOwned) -> Self {
        Self { bundle, ty }
    }

    /// The type of the items of `def`, as `described` carries it; `None` where the file only names it, or for items
    /// without a type.
    fn of(def: &TrackDefOwned, described: &Described) -> Option<Self> {
        let (hash, named) = match &def.items {
            ItemsOwned::ShrinkWrap(ty) | ItemsOwned::WireWeaver { item: Some(ty), .. } => (&ty.bundle, Some(ty)),
            ItemsOwned::WireWeaver { bundle, .. } => (bundle, None),
            _ => return None,
        };
        let bundle = Decoders::decode_bundle(described.bundles.get(hash)?).ok()?;
        let ty = match (named, &def.items) {
            (Some(named), _) => {
                let index = eventfull_field::find_stored(&bundle, &named.krate, &named.path)?;
                bundle.get_ty(index).ok()?.0.clone()
            }
            (None, ItemsOwned::WireWeaver { path, .. }) => eventfull_field::stream_item(&bundle, path)?.ty.clone(),
            (None, _) => return None,
        };
        Some(Self { bundle: Arc::new(bundle), ty })
    }

    /// The value `payload` holds; `None` for bytes that are no value of the type.
    fn value(&self, payload: &[u8]) -> Option<ValueOwned> {
        ValueOwned::des_shrink_wrap_dyn(payload, &self.ty, &self.bundle).ok()
    }
}

/// A track that splits into lanes: its parts, and the type of its items in each run.
#[derive(Clone)]
pub struct Source {
    /// How its items split.
    pub split: Arc<Split>,
    /// The type the split is of.
    newest: Typed,
    /// The types of the runs that define another one.
    others: BTreeMap<RunId, Typed>,
}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Source").field("split", &self.split).finish_non_exhaustive()
    }
}

impl Source {
    /// How the items of `facts`, a track of `store`, split into lanes. `None` for a track shown by a look of a script or a
    /// decoder of the app, which `decoders` know and which goes first, and for one of no type, or with nothing to split.
    ///
    /// # Errors
    ///
    /// The definitions of a run do not read.
    pub fn of(store: &Store, decoders: &Decoders, facts: &TrackFacts) -> Result<Option<Self>, StoreError> {
        if !matches!(facts.kind, TrackShape::Events { .. }) {
            return Ok(None);
        }
        let described = store.described(facts.run)?;
        let Some(def) = described.track_by_id(facts.id) else {
            return Ok(None);
        };
        let decoder = decoders.for_described_def(def, &described);
        if decoder.kind() != DecoderKind::Fields {
            return Ok(None);
        }
        let graphs = decoder.graphs();
        let Some(newest) = Typed::of(def, &described) else {
            return Ok(None);
        };
        let split = Split::of(&newest.bundle, &newest.ty, &graphs);
        if graphs.is_number() || split.parts.is_empty() {
            return Ok(None);
        }
        let others = others(store, facts.id, &def.items)?;
        Ok(Some(Self { split: Arc::new(split), newest, others }))
    }

    /// `split` of items that are all of the type `typed`.
    pub fn alone(split: Split, typed: Typed) -> Self {
        Self { split: Arc::new(split), newest: typed, others: BTreeMap::new() }
    }

    /// The type of the items of `run`.
    fn typed(&self, run: RunId) -> &Typed {
        self.others.get(&run).unwrap_or(&self.newest)
    }

    /// The value of an item of `run`; `None` for bytes that are no value of its type.
    pub(crate) fn value(&self, run: RunId, payload: &[u8]) -> Option<ValueOwned> {
        self.typed(run).value(payload)
    }

    /// Whether the unit of a number among the parts comes with each value.
    pub(crate) fn has_units_in_values(&self) -> bool {
        self.split.parts.iter().any(|part| has_unit_in_value(&part.ty, &self.newest.bundle))
    }

    /// The parts that have words.
    pub(crate) fn worded(&self) -> impl Iterator<Item = &Part> {
        self.split.own().filter(|part| part.kind != Kind::Number)
    }

    /// What reads the numbers of this split out of the items of `run`, by the path of each.
    pub fn numbers(&self, run: RunId) -> TrackDecoder {
        let ty = ItemType::new(NUMBERS.0, NUMBERS.1);
        let mut decoders = Decoders::default();
        let numbers = Numbers {
            split: Arc::clone(&self.split),
            of: self.typed(run).clone(),
            newest: Arc::clone(&self.newest.bundle),
        };
        decoders.register(ty.clone(), Arc::new(numbers));
        decoders.for_type(Some(&ty))
    }
}

/// The types of the runs of `track` whose items are not `items`.
fn others(store: &Store, track: TrackId, items: &ItemsOwned) -> Result<BTreeMap<RunId, Typed>, StoreError> {
    let mut others: BTreeMap<RunId, Typed> = BTreeMap::new();
    let mut seen: Vec<(ItemsOwned, Typed)> = Vec::new();
    for layer in &store.timeline()?.track(track)?.layers {
        let described = store.described(layer.run)?;
        let Some(def) = described.track_by_id(track).filter(|def| def.items != *items) else {
            continue;
        };
        let known = seen.iter().find(|(own, _)| *own == def.items).map(|(_, typed)| typed.clone());
        if let Some(typed) = known.or_else(|| Typed::of(def, &described)) {
            seen.push((def.items.clone(), typed.clone()));
            others.insert(layer.run, typed);
        }
    }
    Ok(others)
}

/// Reads the numbers of a split for the timeline's graphs.
struct Numbers {
    split: Arc<Split>,
    of: Typed,
    /// The bundle that the types of the parts are of.
    newest: Arc<ApiBundleOwned>,
}

impl Numbers {
    fn parts(&self) -> impl Iterator<Item = &Part> {
        self.split.own().filter(|part| part.kind == Kind::Number)
    }
}

impl Decoder for Numbers {
    fn labels(&self, _payload: &[u8], _flags: u32, _digits: u8, _out: &mut Texts) {}

    fn tooltip(&self, _payload: &[u8], _flags: u32, _digits: u8, _out: &mut Tooltip) {}

    fn numbers(&self, payload: &[u8], _flags: u32, out: &mut Vec<NumberField>) {
        let Some(item) = self.of.value(payload) else { return };
        let there = self.parts().filter(|part| part.number(&item, &self.newest).is_some());
        out.extend(there.map(|part| NumberField::with_unit(&part.path, &part.unit)));
    }

    fn number(&self, payload: &[u8], _flags: u32, path: &str) -> Option<f64> {
        let part = self.parts().find(|part| part.path == path)?;
        part.number(&self.of.value(payload)?, &self.newest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_view::decode::GraphFields;
    use sw_own_types_testkit::{Drive, Status, api, status_type};

    #[test]
    fn the_numbers_of_a_variant_read_from_its_bytes() {
        let split = Split::of(api(), &status_type(), &GraphFields::default());
        let source = Source::alone(split, Typed::new(Arc::new(api().clone()), status_type()));
        let numbers = source.numbers(RunId { record: [0; 16], nonce: 0 });
        let item = Status { drive: Drive::Hold(12), ..Status::default() }.bytes();
        assert_eq!(numbers.number(&item, 0, "drive.Hold"), Some(12.0));
        assert_eq!(numbers.number(&item, 0, "drive.Speed.rpm"), None, "no data, not zero");
        assert_eq!(numbers.number(&[], 0, "drive.Hold"), None, "bytes that are no item");
    }
}
