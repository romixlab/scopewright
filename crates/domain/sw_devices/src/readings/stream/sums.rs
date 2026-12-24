//! What a follower of a stream has since its last reading: the numbers of each channel, or how many items came.

use super::{HELD, Sent, Shared, Told, after, span};
use crate::streams::{DeviceStream, item_type_at};
use std::collections::{BTreeMap, VecDeque};
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_session_api::{ChannelReadingOwned, READING_CHANNELS_MAX};
use wire_weaver::by_path::item_at;
use ww_quantity::{DynQuantity, DynUnit, coded_of, is_quantity};
use ww_self::{ApiBundleOwned, Batching, FieldsOwned, FieldsValueOwned, Length, SERIES_DEPTH_MAX, SeriesShape, TypeOwned, ValueOwned};
use ww_si::units::{Item, Ratio};
use ww_si::ww_numeric::NumericValue;
use ww_si::{AnyQuantityOwned, Count, Prefix, SIExprOwned, Unit as _};

/// The field of a `ww_si::Timed` that holds its value.
const VALUE: &str = "value";

/// How the numbers of a stream's values are read, one for each channel.
pub(super) struct Numbers {
    value: TypeOwned,
    /// What a plain stream gives in place of the value alone, where its items are batched with their times.
    timed: Option<TypeOwned>,
}

/// One number in its unit, without a prefix.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Number {
    value: f64,
    unit: DynUnit,
}

impl Numbers {
    /// How the values of `stream` are read; `None` for one whose items are no samples of numbers, or of more numbers
    /// than a reading has channels.
    pub(super) fn of(api: &ApiBundleOwned, stream: &DeviceStream) -> Option<Self> {
        if !stream.is_measured() {
            return None;
        }
        let value = item_type_at(api, &stream.path)?.clone();
        if usize::try_from(channels(api, &value, 0)?.get()).ok()? > READING_CHANNELS_MAX {
            return None;
        }
        let batched = item_at(api, &stream.path)?
            .kind
            .as_stream_fn()
            .filter(|stream| stream.batched == Some(Batching::Timed));
        let timed = match batched {
            Some(stream) => Some(stream.path_item_ty(api).ok()?),
            None => None,
        };
        Some(Self { value, timed })
    }

    /// The numbers of the item in `bytes`, an `entry` of a plain stream or a value alone; none where the bytes are no
    /// such item. A channel is `None` where the device says that it has no value.
    pub(super) fn read(&self, api: &ApiBundleOwned, bytes: &[u8], entry: bool) -> Vec<Option<Number>> {
        let timed = self.timed.as_ref().filter(|_| entry);
        let Ok(mut value) = ValueOwned::des_shrink_wrap_dyn(bytes, timed.unwrap_or(&self.value), api) else {
            return Vec::new();
        };
        if timed.is_some() {
            let ValueOwned::Struct { fields: FieldsValueOwned::Named(fields) } = value else {
                return Vec::new();
            };
            let Some((_, inner)) = fields.into_iter().find(|(name, _)| name == VALUE) else {
                return Vec::new();
            };
            value = inner;
        }
        let mut numbers = Vec::new();
        leaves(api, &self.value, &value, &mut numbers);
        numbers
    }
}

/// Whether a value of `ty` is one number with a unit, or a code that says why there is none.
fn is_one_number(ty: &TypeOwned, api: &ApiBundleOwned) -> bool {
    is_quantity(ty, api) || coded_of(ty, api).is_some()
}

/// How many numbers [leaves] finds in a value of `ty`, which lies `depth` levels deep; `None` where it holds anything
/// else. A coded number counts too: it is a number, or a code that says why there is none, so it is no plain series.
fn channels(api: &ApiBundleOwned, ty: &TypeOwned, depth: usize) -> Option<Count<Item, u32>> {
    if depth > SERIES_DEPTH_MAX {
        return None;
    }
    if is_one_number(ty, api) {
        return Some(Count::new(1));
    }
    if let Ok(SeriesShape::Channels(channels)) = api.series_shape(ty) {
        return Some(Count::new(channels));
    }
    match ty.get_in_line(api).ok()? {
        TypeOwned::Array { len: Length::Fixed(len), ty } => {
            let each = channels(api, ty, depth + 1)?.get();
            Some(Count::new(each.checked_mul(len.0)?))
        }
        TypeOwned::Struct(item) => channels_of_fields(api, &item.fields, depth + 1),
        _ => None,
    }
}

/// How many numbers the `fields` of a struct hold together, as [channels] counts them.
fn channels_of_fields(api: &ApiBundleOwned, fields: &FieldsOwned, depth: usize) -> Option<Count<Item, u32>> {
    let (FieldsOwned::Named(fields) | FieldsOwned::Unnamed(fields)) = fields else {
        return None;
    };
    let add = |all: u32, each: Count<Item, u32>| all.checked_add(each.get());
    fields.iter().try_fold(0, |all, field| add(all, channels(api, &field.ty, depth)?)).map(Count::new)
}

/// Puts the numbers of `value` of type `ty` into `numbers`, in the order of its fields. The type's shape was checked,
/// which bounds its depth.
fn leaves(api: &ApiBundleOwned, ty: &TypeOwned, value: &ValueOwned, numbers: &mut Vec<Option<Number>>) {
    if let Some(quantity) = DynQuantity::from_value(value, ty, api) {
        numbers.push(of_quantity(quantity));
        return;
    }
    if is_one_number(ty, api) {
        numbers.push(None);
        return;
    }
    match (ty.get_in_line(api), value) {
        (_, ValueOwned::Numeric(plain)) => numbers.push(number(plain.to_f64(), ratio())),
        (_, ValueOwned::Bool(on)) => numbers.push(number(f64::from(u8::from(*on)), ratio())),
        (Ok(TypeOwned::Array { ty, .. }), ValueOwned::Array(items)) => {
            for item in items {
                leaves(api, ty, item, numbers);
            }
        }
        (Ok(TypeOwned::Struct(item)), ValueOwned::Struct { fields }) => leaves_of_fields(api, (&item.fields, fields), numbers),
        _ => {}
    }
}

/// Puts the numbers of a struct's fields into `numbers`, as [leaves] does.
fn leaves_of_fields(api: &ApiBundleOwned, fields: (&FieldsOwned, &FieldsValueOwned), numbers: &mut Vec<Option<Number>>) {
    match fields {
        (FieldsOwned::Named(types), FieldsValueOwned::Named(values)) => {
            for (field, (_, value)) in types.iter().zip(values) {
                leaves(api, &field.ty, value, numbers);
            }
        }
        (FieldsOwned::Unnamed(types), FieldsValueOwned::Unnamed(values)) => {
            for (field, value) in types.iter().zip(values) {
                leaves(api, &field.ty, value, numbers);
            }
        }
        _ => {}
    }
}

/// The number of `quantity` in its unit. A point is told from the zero of that unit: 25 °C is 298.15 K.
fn of_quantity(quantity: DynQuantity) -> Option<Number> {
    let value = match &quantity.origin {
        Some(_) => quantity.to_si_f64()? / quantity.unit.factor()?,
        None => quantity.to_f64(),
    };
    number(value, quantity.unit)
}

fn number(value: f64, unit: DynUnit) -> Option<Number> {
    value.is_finite().then_some(Number { value, unit })
}

/// The unit of a plain number.
fn ratio() -> DynUnit {
    DynUnit::from_expr(Ratio::EXPR)
}

/// What each follower has, and the newest value, which one who comes later starts from.
#[derive(Default)]
pub(super) struct Tally {
    pub(super) followers: BTreeMap<u64, Sums>,
    newest: Option<Newest>,
    pub(super) sent: Sent,
    /// The link to the device is down.
    pub(super) away: bool,
}

/// The bytes of the newest value of a stream of numbers.
struct Newest {
    bytes: Vec<u8>,
    entry: bool,
}

impl Tally {
    /// The items are `sent` from now on: averages begin anew where that changes.
    pub(super) fn turn(&mut self, sent: Sent) {
        if self.sent != sent {
            self.sent = sent;
            self.followers.values_mut().for_each(Sums::restart);
        }
    }

    /// Takes one item at `now`; false when it says that the stream ended.
    pub(super) fn take(&mut self, shared: &Shared, told: Told<'_>, now: SessionTime) -> bool {
        let (bytes, entry) = match told {
            Told::Entry(bytes) => (bytes, true),
            Told::Value(bytes) => (bytes, false),
            Told::Away => {
                self.away = true;
                self.newest = None;
                self.followers.values_mut().for_each(Sums::forget);
                return true;
            }
            Told::Back => {
                self.away = false;
                return true;
            }
            Told::Ended => return false,
            Told::Other => return true,
        };
        self.away = false;
        let Some(numbers) = &shared.numbers else {
            self.followers.values_mut().for_each(Sums::count);
            return true;
        };
        let newest = self.newest.get_or_insert_with(|| Newest { bytes: Vec::new(), entry });
        newest.entry = entry;
        newest.bytes.clear();
        newest.bytes.extend_from_slice(bytes);
        if !self.followers.is_empty() {
            let values = numbers.read(&shared.api, bytes, entry);
            let sent = self.sent;
            self.followers.values_mut().for_each(|sums| sums.add(&values, sent, now));
        }
        true
    }

    /// The numbers of the newest value; none before the first.
    pub(super) fn newest_numbers(&self, shared: &Shared) -> Vec<Option<Number>> {
        match (&self.newest, &shared.numbers) {
            (Some(newest), Some(numbers)) => numbers.read(&shared.api, &newest.bytes, newest.entry),
            _ => Vec::new(),
        }
    }

    /// Whether anyone still reads the stream.
    pub(super) fn is_followed(&self) -> bool {
        self.followers.values().any(|sums| !sums.ended)
    }

    /// Nobody reads the stream: its newest value grows old unseen.
    pub(super) fn forget_newest(&mut self) {
        self.newest = None;
    }

    /// The stream ended for all who follow it now; one who comes later opens it again.
    pub(super) fn end(&mut self) {
        self.newest = None;
        self.followers.values_mut().for_each(|sums| sums.ended = true);
    }
}

/// What came for one follower since its last reading.
pub(super) struct Sums {
    /// When that reading was.
    pub(super) since: SessionTime,
    /// The stream ended while it was followed.
    pub(super) ended: bool,
    /// Something came since that reading.
    pub(super) came: bool,
    items: Count<Item, u64>,
    /// Its channels; `None` for one that had no value yet.
    channels: Vec<Option<ChannelSum>>,
}

impl Sums {
    /// Of one who follows from `now` on, when the stream's value is `newest`.
    pub(super) fn new(now: SessionTime, newest: Vec<Option<Number>>) -> Self {
        Self {
            since: now,
            ended: false,
            came: false,
            items: Count::new(0),
            channels: newest.into_iter().map(|number| number.map(|number| ChannelSum::new(number, now))).collect(),
        }
    }

    /// Counts one item.
    pub(super) fn count(&mut self) {
        self.came = true;
        self.items = self.items.saturating_add(Count::new(1));
    }

    /// Takes the `numbers` of one item that came at `now`.
    pub(super) fn add(&mut self, numbers: &[Option<Number>], sent: Sent, now: SessionTime) {
        self.came |= !numbers.is_empty();
        if self.channels.len() < numbers.len() {
            self.channels.resize_with(numbers.len(), || None);
        }
        for (channel, number) in self.channels.iter_mut().zip(numbers) {
            let Some(number) = number else { continue };
            match channel {
                Some(sum) if sum.unit == number.unit => sum.add(number.value, sent, now),
                other => other.insert(ChannelSum::new(number.clone(), now)).add(number.value, sent, now),
            }
        }
    }

    /// Averages begin anew, as the items are sent in another way.
    pub(super) fn restart(&mut self) {
        self.channels.iter_mut().flatten().for_each(ChannelSum::restart);
    }

    /// The device went: its values hold no longer.
    pub(super) fn forget(&mut self) {
        self.channels.clear();
    }

    /// Each channel's reading up to `now`, of numbers or of a count of items, and starts the next one.
    pub(super) fn take(&mut self, numbers: bool, sent: Sent, now: SessionTime) -> Vec<ChannelReadingOwned> {
        self.since = now;
        self.came = false;
        let items = core::mem::replace(&mut self.items, Count::new(0));
        if !numbers {
            return vec![ChannelReadingOwned::Items { items }];
        }
        if self.channels.iter().all(Option::is_none) {
            return Vec::new();
        }
        self.channels
            .iter_mut()
            .map(|channel| channel.as_mut().map_or_else(no_value, |sum| sum.take(sent, now)))
            .collect()
    }
}

/// A channel without a value beside others that have one: not a number, so that the others keep their places.
fn no_value() -> ChannelReadingOwned {
    let none = || quantity(f64::NAN, &ratio());
    ChannelReadingOwned::Value {
        lowest: none(),
        highest: none(),
        average: none(),
        held: none(),
        over: Count::new(0),
    }
}

/// The numbers of one channel since the last reading, and its highest values of the last seconds.
struct ChannelSum {
    unit: DynUnit,
    last: f64,
    /// Up to when `last` is in the sum, for a value that holds.
    counted: SessionTime,
    lowest: f64,
    highest: f64,
    sum: f64,
    /// Samples in the sum, or nanoseconds of a value that holds.
    weight: f64,
    peaks: VecDeque<(SessionTime, f64)>,
}

impl ChannelSum {
    fn new(first: Number, now: SessionTime) -> Self {
        let Number { value, unit } = first;
        Self {
            unit,
            last: value,
            counted: now,
            lowest: value,
            highest: value,
            sum: 0.0,
            weight: 0.0,
            peaks: VecDeque::new(),
        }
    }

    fn add(&mut self, value: f64, sent: Sent, now: SessionTime) {
        match sent {
            Sent::Samples => {
                if self.weight == 0.0 {
                    // Until a sample came, the bounds are those of the value before.
                    (self.lowest, self.highest) = (value, value);
                }
                self.sum += value;
                self.weight += 1.0;
                self.counted = now;
            }
            Sent::Changes => self.hold(now),
        }
        self.last = value;
        self.lowest = self.lowest.min(value);
        self.highest = self.highest.max(value);
    }

    /// Counts the last value for the time it held.
    fn hold(&mut self, now: SessionTime) {
        let held = span(self.counted, now).get() as f64;
        self.sum += self.last * held;
        self.weight += held;
        self.counted = now;
    }

    fn restart(&mut self) {
        (self.sum, self.weight) = (0.0, 0.0);
        (self.lowest, self.highest) = (self.last, self.last);
    }

    fn take(&mut self, sent: Sent, now: SessionTime) -> ChannelReadingOwned {
        if sent == Sent::Changes {
            self.hold(now);
        }
        let average = if self.weight > 0.0 { self.sum / self.weight } else { self.last };
        while self.peaks.front().is_some_and(|(at, _)| after(*at, HELD) < now) {
            self.peaks.pop_front();
        }
        self.peaks.push_back((now, self.highest));
        let held = self.peaks.iter().fold(self.highest, |held, (_, peak)| held.max(*peak));
        let reading = ChannelReadingOwned::Value {
            lowest: quantity(self.lowest, &self.unit),
            highest: quantity(self.highest, &self.unit),
            average: quantity(average, &self.unit),
            held: quantity(held, &self.unit),
            // The device tells no ends of its scale.
            over: Count::new(0),
        };
        self.restart();
        self.counted = now;
        reading
    }
}

/// `value` in `unit`; a plain number where the unit is one the API does not define.
fn quantity(value: f64, unit: &DynUnit) -> AnyQuantityOwned {
    AnyQuantityOwned {
        prefix: Prefix::Unit,
        value: NumericValue::F64(value),
        unit: unit.to_si_expr().unwrap_or_else(|| SIExprOwned::from(Ratio::EXPR)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_self::OriginDefOwned;
    use ww_si::exact_units::{Magnitude, MarkerIdOwned, Offset};
    use ww_si::units::Kelvin;

    #[test]
    fn a_point_is_told_from_the_zero_of_its_unit() {
        let zero = Offset::decimal(27_315, -2);
        let celsius = OriginDefOwned {
            id: MarkerIdOwned { crate_name: "exact_units".into(), name: "Celsius".into() },
            unit: (*Kelvin::EXPR.def().expect("a named unit")).into(),
            symbol: "°C".into(),
            reference: ww_self::units::unit_zero(),
            offset: zero,
            modulus: None,
            step: Magnitude::ONE,
            shown: zero,
        };
        let reading = DynQuantity::new(Prefix::Centi, NumericValue::I16(2_500), DynUnit::from_expr(Kelvin::EXPR));
        let difference = of_quantity(reading.clone()).expect("a number");
        let point = of_quantity(DynQuantity { origin: Some(celsius), ..reading }).expect("a number");
        assert!((difference.value - 25.0).abs() < 1e-9, "25 K: {difference:?}");
        assert!((point.value - 298.15).abs() < 1e-9, "25 °C: {point:?}");
    }
}
