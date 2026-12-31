//! A topic whose messages have numbers and states, a track for each.

use super::items::{Lane, count};
use super::track::{TRACKS_MAX, unique};
use crate::decode::{Decoder, ELEMENTS_MAX, Fault, Leaf, Sink};
use eventfull_reader_module::tables::name;
use std::collections::{BTreeMap, BTreeSet};
use sw_can_items::{CAN_LABEL_MAX, RawNumber, SignalNumber, SignalQuantity, SignalState};
use sw_dbc::{KnownUnit, known_unit};
use ww_api::prelude::{MaxLen, SerializeShrinkWrap as _};
use ww_si::units::Item;
use ww_si::{Count, Nanos, Rounding, prefix};

/// Most fields of a file that are remembered, those without a track among them: a message in JSON may name new ones in
/// every line.
const FIELDS_MAX: usize = 8_192;
/// Most different texts of a state that get a number of their own.
const TEXTS_MAX: usize = 256;
/// The bytes of the longest item: a number with its unit, or a state with the longest text.
const ITEM_BYTES_MAX: usize = CAN_LABEL_MAX + 128;
/// The largest whole number that a double holds with all smaller ones.
const WHOLE_MAX: i128 = 1 << 53;

/// What is counted while the items are written.
#[derive(Debug, Default)]
pub(super) struct Counts {
    /// Items that stand later than their time.
    pub(super) late: Count<Item, u64>,
    /// Numbers that are none or without end.
    pub(super) not_finite: Count<Item, u64>,
    /// Whole numbers that are rounded.
    pub(super) rounded: Count<Item, u64>,
    /// Texts that are cut.
    pub(super) cut: Count<Item, u64>,
    /// Values of another kind than the first of their field.
    pub(super) other_kind: Count<Item, u64>,
    /// Values of fields that have no track, for the file has too many.
    pub(super) homeless: Count<Item, u64>,
    /// Fields that hold a time.
    pub(super) moments: Count<Item, u64>,
}

/// What the tracks of all topics share while they are found.
#[derive(Debug, Default)]
pub(super) struct Shared {
    /// The labels of the tracks.
    pub(super) labels: BTreeSet<String>,
    /// How many fields are remembered.
    fields: usize,
    pub(super) counts: Counts,
}

impl Shared {
    /// Whether one more track fits.
    pub(super) fn has_room(&self) -> bool {
        self.labels.len() < TRACKS_MAX
    }
}

/// What the items of a field's track are.
#[derive(Debug)]
pub(super) enum Kind {
    Quantity(KnownUnit),
    Number,
    /// The texts it had, each with its number.
    State(BTreeMap<String, u64>),
}

/// A field of the messages.
#[derive(Debug)]
pub(super) enum Field {
    Track(Lane, Kind),
    /// It has no track, for this reason.
    Left(String),
    /// It is a time.
    Moment,
}

/// A topic of values.
#[derive(Debug)]
pub(super) struct Values {
    /// Its name, as the first part of the labels.
    name: String,
    /// The names and the units that the file gives its fields.
    metadata: BTreeMap<String, String>,
    pub(super) fields: BTreeMap<String, Field>,
}

impl Values {
    pub(super) fn new(name: String, metadata: BTreeMap<String, String>) -> Self {
        Self { name, metadata, fields: BTreeMap::new() }
    }

    /// Makes the tracks of the fields that `data` has.
    pub(super) fn find(&mut self, decoder: &Decoder, data: &[u8], shared: &mut Shared) -> Result<(), Fault> {
        decoder.decode(data, &mut Finding { topic: self, shared })
    }

    /// Writes the values of `data` at `at`.
    pub(super) fn put(&mut self, decoder: &Decoder, (at, data): (Nanos<i64>, &[u8]), counts: &mut Counts) -> Result<(), Fault> {
        decoder.decode(data, &mut Putting { fields: &mut self.fields, at, counts })
    }

    /// The label and the kind of the track of the numbers at `path`.
    fn number(&self, path: &str, is_seconds: bool) -> (String, Kind) {
        let label = self.label(path);
        let own = if is_seconds { Some("s") } else { None };
        let unit = own
            .or_else(|| self.metadata.get(&format!("unit.{path}")).map(String::as_str))
            .unwrap_or_default()
            .trim();
        match known_unit(unit) {
            _ if unit.is_empty() => (label, Kind::Number),
            Some(unit) => (label, Kind::Quantity(unit)),
            None => (format!("{label} ({unit})"), Kind::Number),
        }
    }

    /// The label of the field at `path`: a timeline groups its tracks by the parts between the dots.
    fn label(&self, path: &str) -> String {
        let named = self.metadata.get(&format!("name.{path}")).map_or(path, String::as_str).trim();
        if named.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{named}", self.name)
        }
    }
}

/// Makes the tracks of a topic.
struct Finding<'t> {
    topic: &'t mut Values,
    shared: &'t mut Shared,
}

impl Finding<'_> {
    /// Notes the field at `path`, which `field` makes, where it is new and there is room for it.
    fn note(&mut self, path: &str, field: impl FnOnce(&mut Self) -> Field) {
        if self.topic.fields.contains_key(path) || self.shared.fields >= FIELDS_MAX {
            return;
        }
        self.shared.fields += 1;
        let field = field(self);
        self.topic.fields.insert(path.to_owned(), field);
    }

    /// The track of the field with `label`, if there is room for one.
    fn track(&mut self, (label, kind): (String, Kind)) -> Field {
        if !self.shared.has_room() {
            return Field::Left(format!("the file has more values than the {TRACKS_MAX} tracks there may be"));
        }
        Field::Track(Lane::new(unique(&name(&label), &mut self.shared.labels)), kind)
    }
}

impl Sink for Finding<'_> {
    fn leaf(&mut self, path: &str, leaf: Leaf<'_>) {
        self.note(path, |finding| match leaf {
            Leaf::Number(_) | Leaf::Whole(_) => {
                let number = finding.topic.number(path, false);
                finding.track(number)
            }
            Leaf::Lasts(_) => {
                let number = finding.topic.number(path, true);
                finding.track(number)
            }
            Leaf::Flag(_) | Leaf::Named(..) | Leaf::Text(_) => {
                let label = finding.topic.label(path);
                finding.track((label, Kind::State(BTreeMap::new())))
            }
            Leaf::Bytes(_) => Field::Left("it holds bytes".to_owned()),
            Leaf::Moment => {
                count(&mut finding.shared.counts.moments);
                Field::Moment
            }
        });
    }

    fn long(&mut self, path: &str, length: Count<Item, u64>) {
        let length = length.get();
        self.note(path, |_| Field::Left(format!("it is a list of {length} values, more than {ELEMENTS_MAX}")));
    }
}

/// Writes the values of a message.
struct Putting<'t> {
    fields: &'t mut BTreeMap<String, Field>,
    at: Nanos<i64>,
    counts: &'t mut Counts,
}

impl Sink for Putting<'_> {
    fn leaf(&mut self, path: &str, leaf: Leaf<'_>) {
        let (lane, kind) = match self.fields.get_mut(path) {
            Some(Field::Track(lane, kind)) => (lane, kind),
            Some(Field::Left(_) | Field::Moment) => return,
            None => return count(&mut self.counts.homeless),
        };
        if let Kind::State(texts) = kind {
            match state(leaf, texts, self.counts) {
                Some(item) => lane.state(self.at, &item, &mut self.counts.late),
                None => count(&mut self.counts.other_kind),
            }
            return;
        }
        let Some(value) = number(leaf, self.counts) else {
            return count(&mut self.counts.other_kind);
        };
        if !value.is_finite() {
            return count(&mut self.counts.not_finite);
        }
        let mut buffer = [0; ITEM_BYTES_MAX];
        let item = match kind {
            Kind::Quantity(unit) => SignalQuantity { value: unit.of(value) }.to_ww_bytes(&mut buffer),
            _ => SignalNumber { value }.to_ww_bytes(&mut buffer),
        };
        lane.instant(self.at, item.expect("ITEM_BYTES_MAX holds a number with its unit"), &mut self.counts.late);
    }

    fn long(&mut self, _path: &str, _length: Count<Item, u64>) {}
}

/// `leaf` as a number; none for a value of another kind.
fn number(leaf: Leaf<'_>, counts: &mut Counts) -> Option<f64> {
    Some(match leaf {
        Leaf::Number(value) => value,
        Leaf::Lasts(span) => span.to_rounded::<prefix::One, f64>(Rounding::NearestEven)?.get(),
        Leaf::Whole(value) => {
            if value.abs() > WHOLE_MAX {
                count(&mut counts.rounded);
            }
            value as f64
        }
        _ => return None,
    })
}

/// `leaf` as the item of a state, whose `texts` had their numbers so far; none for a value of another kind.
fn state(leaf: Leaf<'_>, texts: &mut BTreeMap<String, u64>, counts: &mut Counts) -> Option<Vec<u8>> {
    let (raw, label) = match leaf {
        Leaf::Flag(flag) => (RawNumber::Unsigned(flag.into()), Some(if flag { "true" } else { "false" })),
        Leaf::Named(number, name) => (RawNumber::Signed(number), name),
        Leaf::Whole(number) => (RawNumber::Signed(i64::try_from(number).ok()?), None),
        Leaf::Text(text) => (RawNumber::Unsigned(place(text, texts)), Some(text)),
        _ => return None,
    };
    let label = label.map(|label| MaxLen::new(cut::<CAN_LABEL_MAX>(label, counts)).expect("it is cut to the most"));
    let mut buffer = [0; ITEM_BYTES_MAX];
    let item = SignalState { raw, label }.to_ww_bytes(&mut buffer);
    Some(item.expect("ITEM_BYTES_MAX holds the longest text").to_vec())
}

/// The number of `text`: its place in the order in which the texts of the field came.
fn place(text: &str, texts: &mut BTreeMap<String, u64>) -> u64 {
    let next = texts.len() as u64;
    if let Some(place) = texts.get(text) {
        return *place;
    }
    if texts.len() < TEXTS_MAX {
        texts.insert(text.to_owned(), next);
    }
    next
}

/// `text` cut to `MAX` bytes, which is counted.
pub(super) fn cut<'t, const MAX: usize>(text: &'t str, counts: &mut Counts) -> &'t str {
    if text.len() > MAX {
        count(&mut counts.cut);
    }
    text.get(..text.floor_char_boundary(MAX)).unwrap_or(text)
}
