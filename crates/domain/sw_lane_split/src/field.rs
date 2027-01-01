//! The fields of a track that a view of their own can show (TL-383), whichever way the track is shown: the parts of a type
//! that splits, and the numbers that a decoder, a look or a plain type tells of each item.

use crate::bands::Items as _;
use crate::layers::{Lane, RunEnds, with_lane};
use crate::part::{Kind, Part};
use crate::source::Source;
use eventfull_core::{RunId, TrackId};
use eventfull_store::{Store, StoreError, TrackFacts, TrackShape};
use eventfull_time::Tick;
use eventfull_view::decode::{Decoders, TrackDecoder};
use std::collections::BTreeMap;
use std::fmt;
use ww_si::Count;
use ww_si::units::Item;

/// Most items at the start of a track that are read for the numbers a decoder tells of them.
pub const ITEMS_READ_MAX: Count<Item, u64> = Count::new(256);

/// A field of the items of a track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// Its names from the item down, joined by dots; empty for an item that is the value itself.
    pub path: String,
    /// The unit of a number, empty without one.
    pub unit: String,
    /// What a lane of it shows.
    pub kind: Kind,
}

impl Field {
    /// The field that is the part `part` of an item.
    fn of_part(part: &Part) -> Self {
        Self {
            path: part.path.clone(),
            unit: part.unit.clone(),
            kind: part.kind,
        }
    }

    /// Whether it is a number: it draws as a graph, over others of its unit, and goes on an axis.
    pub fn is_number(&self) -> bool {
        matches!(self.kind, Kind::Graph | Kind::Number)
    }
}

/// The numbers of a stretch of the items of a track, in order of time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Numbers {
    /// From when on each holds; `None` where nothing is known from then on, or an item has no such number.
    pub changes: Vec<(Tick, Option<f64>)>,
    /// The place of the item after them.
    pub next: u64,
    /// Items after them that were not read.
    pub left: u64,
    /// From when on the last of [Self::changes] is no longer known; `None` where only the next item ends it.
    pub known_to: Option<Tick>,
}

/// The fields of one track, and what reads their numbers in each of its runs.
#[derive(Clone)]
pub struct Fields {
    /// They, in the order of the type.
    pub list: Vec<Field>,
    /// How the items split, where they do.
    source: Option<Source>,
    /// What tells the numbers of the items of each run.
    decoders: BTreeMap<RunId, TrackDecoder>,
    /// That of the newest run, for one recorded since.
    newest: TrackDecoder,
}

impl fmt::Debug for Fields {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fields").field("list", &self.list).finish_non_exhaustive()
    }
}

/// What tells the numbers of the items of `track` in `run`; `None` where the run has no such track.
fn decoder_in((store, decoders): (&Store, &Decoders), track: TrackId, run: RunId) -> Result<Option<TrackDecoder>, StoreError> {
    let described = store.described(run)?;
    Ok(described.track_by_id(track).map(|def| decoders.for_described_def(def, &described)))
}

/// [decoder_in] each run of `track`.
fn decoders_of(from: (&Store, &Decoders), track: TrackId) -> Result<BTreeMap<RunId, TrackDecoder>, StoreError> {
    let mut of_runs = BTreeMap::new();
    for layer in &from.0.timeline()?.track(track)?.layers {
        if let Some(decoder) = decoder_in(from, track, layer.run)? {
            of_runs.insert(layer.run, decoder);
        }
    }
    Ok(of_runs)
}

/// Gives each number of `list` without a unit the one that `told`, the numbers of some items, has at its path: the unit of such
/// a number comes with each value.
fn take_units(list: &mut [Field], told: &[Field]) {
    for field in list.iter_mut().filter(|field| field.is_number() && field.unit.is_empty()) {
        if let Some(known) = told.iter().find(|known| known.path == field.path) {
            field.unit.clone_from(&known.unit);
        }
    }
}

impl Fields {
    /// The fields of `facts`, a track of `store` whose items `decoders` show. `None` for a track of samples.
    ///
    /// # Errors
    ///
    /// The store does not read.
    pub fn of(store: &Store, decoders: &Decoders, facts: &TrackFacts) -> Result<Option<Self>, StoreError> {
        if !matches!(facts.kind, TrackShape::Events { .. }) {
            return Ok(None);
        }
        let Some(newest) = decoder_in((store, decoders), facts.id, facts.run)? else {
            return Ok(None);
        };
        let mut fields = Self {
            list: Vec::new(),
            source: Source::of(store, decoders, facts)?,
            decoders: decoders_of((store, decoders), facts.id)?,
            newest,
        };
        fields.list = match &fields.source {
            Some(source) => source.split.parts.iter().map(Field::of_part).collect(),
            None => with_lane(store, facts, &mut RunEnds::default(), |lane| fields.told(lane))?,
        };
        if fields.source.as_ref().is_some_and(Source::has_units_in_values) {
            let told = with_lane(store, facts, &mut RunEnds::default(), |lane| fields.told(lane))?;
            take_units(&mut fields.list, &told);
        }
        Ok(Some(fields))
    }

    /// The numbers that the first items of `lane` tell, in the order they come up.
    fn told(&self, lane: &Lane<'_>) -> Result<Vec<Field>, StoreError> {
        let mut told: Vec<Field> = Vec::new();
        let (first, end) = lane.places();
        for place in first..end.min(first.saturating_add(ITEMS_READ_MAX.get())) {
            let decoder = lane.run_of(place).map_or(&self.newest, |run| self.own(run));
            let numbers = lane.with_payload(place, |payload| decoder.numbers(payload, 0))?;
            for number in numbers.unwrap_or_default() {
                if told.iter().all(|known| known.path != number.path) {
                    let unit = number.symbol().to_owned();
                    told.push(Field { path: number.path, unit, kind: Kind::Graph });
                }
            }
        }
        Ok(told)
    }

    /// The field at `path`.
    pub fn get(&self, path: &str) -> Option<&Field> {
        self.list.iter().find(|field| field.path == path)
    }

    /// How the items split, where they do: what shows a field that is no number.
    pub fn source(&self) -> Option<&Source> {
        self.source.as_ref()
    }

    fn own(&self, run: RunId) -> &TrackDecoder {
        self.decoders.get(&run).unwrap_or(&self.newest)
    }

    /// What reads the number `field` out of the items of `run`.
    pub fn numbers(&self, run: RunId, field: &Field) -> TrackDecoder {
        match &self.source {
            Some(source) if field.kind == Kind::Number => source.numbers(run),
            _ => self.own(run).clone(),
        }
    }
    /// The numbers of `field` in at most `most` items of `lane` from the one at the place `from` on.
    ///
    /// # Errors
    ///
    /// The store does not read.
    pub fn read(&self, lane: &Lane<'_>, field: &Field, (from, most): (u64, u64)) -> Result<Numbers, StoreError> {
        let decoders: BTreeMap<RunId, TrackDecoder> = lane.runs().iter().map(|run| (*run, self.numbers(*run, field))).collect();
        let (first, end) = lane.places();
        let from = from.max(first);
        let next = end.min(from.saturating_add(most));
        let mut numbers = Numbers { next, left: end.saturating_sub(next), ..Numbers::default() };
        for place in from..next {
            let Some(start) = lane.start(place)? else { continue };
            if let Some(held_to) = numbers.known_to.filter(|to| *to < start) {
                numbers.changes.push((held_to, None));
            }
            let decoder = lane.run_of(place).and_then(|run| decoders.get(&run));
            let number = match decoder {
                Some(decoder) => lane.with_payload(place, |payload| decoder.number(payload, 0, &field.path))?.flatten(),
                None => None,
            };
            numbers.changes.push((start, number.filter(|number| number.is_finite())));
            numbers.known_to = lane.held_to(place, start);
        }
        Ok(numbers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(path: &str, unit: &str, kind: Kind) -> Field {
        Field { path: path.to_owned(), unit: unit.to_owned(), kind }
    }

    #[test]
    fn a_number_takes_the_unit_that_comes_with_its_values() {
        let mut list = [
            field("angle", "", Kind::Graph),
            field("state", "", Kind::State),
            field("current", "A", Kind::Number),
            field("plain", "", Kind::Number),
        ];
        let told = [
            field("angle", "°", Kind::Graph),
            field("state", "V", Kind::Graph),
            field("current", "mA", Kind::Graph),
        ];
        take_units(&mut list, &told);
        assert_eq!(list.map(|field| field.unit), ["°", "", "A", ""]);
    }
}
