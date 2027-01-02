//! The API the values a panel makes itself are described with, so that their tracks are named, decoded and shown as those of
//! any device (REC-25).
//!
//! No tape outside the store in memory names it: it is no format anything is saved in.

use crate::OwnValue;
use std::sync::{Arc, OnceLock};
use sw_device_capture::bundle_hash;
use sw_devices::{DeviceStream, Feed};
use wire_weaver::by_path::encode;
use wire_weaver::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_api::prelude::*;
use ww_self::{ApiBundleOwned, MarkerDefOwned, TypeLocationOwned, TypeOwned};
use ww_si::prefix::Micro;
use ww_si::units::{Item, Ratio, TABLE, Watt};
use ww_si::ww_numeric::NumericValue;
use ww_si::{Fixed, Index, Overflow, Prefix, PrefixPolicy, Quantity, Rounding, SIExprOwned, UnitDefOwned, UnitNames};

ww_codegen!(crate::own::OwnValuesApi, bundle = "no_docs");

ww_si::unit! {
    /// The unit of a reading: its definition in a track's API is that of the unit the first value came in.
    pub struct ReadingUnit = "unit", [];
}

/// The values panels make themselves.
#[ww_api_root]
#[effect(read)]
pub trait OwnValuesApi {
    /// The values, numbered as they came.
    ww_impl!(value[]: OwnValueApi);
}

/// One value: it has the property of its kind alone.
#[ww_trait]
#[effect(read)]
pub trait OwnValueApi {
    /// A power.
    property!(ro+observe power: Fixed<Watt, Micro, i64>);
    /// The level of a pin: 1 high, 0 low.
    property!(ro+observe level: u8);
    /// A quantity in the unit its first value told.
    property!(ro+observe reading: Fixed<ReadingUnit, Micro, i64>);
}

/// The id of `value[]` in [OwnValuesApi].
const VALUE: u32 = 0;
/// The name of [ReadingUnit] in the API.
const READING_UNIT: &str = "ReadingUnit";

/// An API and the hash a run names it by.
#[derive(Debug, Clone)]
pub(crate) struct Described {
    pub api: Arc<ApiBundleOwned>,
    pub hash: Arc<[u8]>,
}

impl Described {
    /// `api` with its hash; one that does not encode has an empty hash, and adding a track of it tells the error.
    pub(crate) fn new(api: Arc<ApiBundleOwned>) -> Self {
        let hash = api.to_ww_bytes_owned().map(|bytes| bundle_hash(&bytes)).unwrap_or_default();
        Self { api, hash: hash.into() }
    }
}

/// The kinds of values a panel makes, and what tells two of them apart.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum OwnKind {
    Power,
    Level,
    /// In this unit.
    Reading(SIExprOwned),
}

impl OwnKind {
    /// The kind of `value` and its bytes; `None` for no number, or one past the range of a track.
    pub(crate) fn of(value: OwnValue) -> Option<(Self, Vec<u8>)> {
        let (kind, bytes) = match value {
            OwnValue::Power(power) => (Self::Power, encode(&Fixed::<Watt, Micro, i64>::new(micro(power.prefix, power.value)?))),
            OwnValue::Level(high) => (Self::Level, encode(&u8::from(high))),
            OwnValue::Reading(value) => {
                let bytes = encode(&Fixed::<ReadingUnit, Micro, i64>::new(micro(value.prefix, value.value)?));
                (Self::Reading(value.unit), bytes)
            }
        };
        // a number of eight bytes is never too large for a message
        Some((kind, bytes.ok()?))
    }

    /// The API its track is described with; `None` for a unit nothing defines.
    pub(crate) fn described(&self) -> Option<Described> {
        static PLAIN: OnceLock<Described> = OnceLock::new();
        match self {
            Self::Power | Self::Level => Some(PLAIN.get_or_init(|| Described::new(api(None))).clone()),
            Self::Reading(unit) => Some(Described::new(api(Some(definition(unit)?)))),
        }
    }

    /// The property of value number `index` as a stream of its device, called `name`. A value holds until the next.
    pub(crate) fn stream(&self, name: &str, index: Index<Item, u32>) -> DeviceStream {
        let property = match self {
            Self::Power => 0,
            Self::Level => 1,
            Self::Reading(_) => 2,
        };
        DeviceStream {
            name: name.to_owned(),
            path: vec![VALUE, index.get(), property],
            keys: Vec::new(),
            feed: Feed::Property { batched: false },
            series: false,
            blocked: None,
            arguments: Vec::new(),
        }
    }
}

/// `value`, in units of `prefix`, in millionths.
fn micro(prefix: Prefix, value: NumericValue) -> Option<i64> {
    // the prefix is scaled alike for every unit
    Quantity::<Ratio>::from_parts(prefix, value).to_in(Prefix::Micro, Rounding::NearestEven, Overflow::Checked)
}

/// The definition of `unit` as one named unit: a compound one is named by its symbol. `None` when a part of it is known
/// nowhere.
fn definition(unit: &SIExprOwned) -> Option<UnitDefOwned> {
    if let SIExprOwned::Def(definition) = unit {
        return Some(definition.clone());
    }
    let (dim, scale) = (unit.dim(&TABLE)?, unit.magnitude(&TABLE)?);
    if let SIExprOwned::Def(definition) = unit.resolve(&TABLE).ok()? {
        return Some(definition);
    }
    let symbol = unit.symbol(&TABLE).to_string();
    Some(UnitDefOwned {
        id: own_id(),
        names: UnitNames::new(&symbol, PrefixPolicy::Decimal).into(),
        dim,
        quantity: None,
        scale,
        provenance: ww_si::ProvenanceOwned::Defined,
    })
}

/// The identity of [ReadingUnit].
fn own_id() -> ww_si::MarkerIdOwned {
    ww_si::MarkerIdOwned {
        crate_name: env!("CARGO_CRATE_NAME").to_owned(),
        name: READING_UNIT.to_owned(),
    }
}

/// [OwnValuesApi] as data, its readings in `unit`.
fn api(unit: Option<UnitDefOwned>) -> Arc<ApiBundleOwned> {
    let mut bundle = ApiBundleOwned::from_ww_bytes_owned(&OWN_VALUES_API_BUNDLE).expect("the crate's own bundle decodes");
    if let Some(unit) = unit {
        define(&mut bundle, unit);
    }
    ww_self::generics::prepare(&mut bundle).expect("the crate's own generics instantiate");
    Arc::new(bundle)
}

/// Gives [ReadingUnit] the definition `unit` in `bundle`, under its own identity: one id has one definition in an API.
fn define(bundle: &mut ApiBundleOwned, unit: UnitDefOwned) {
    let markers = bundle.types.iter_mut().filter_map(|location| match location {
        TypeLocationOwned::InLine { ty: TypeOwned::Struct(marker), .. } => marker.extra.as_mut()?.marker.as_mut(),
        _ => None,
    });
    for marker in markers {
        if let MarkerDefOwned::Unit(reading) = marker
            && reading.id == own_id()
        {
            *reading = UnitDefOwned { id: own_id(), ..unit.clone() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{OwnKind, VALUE};
    use crate::OwnValue;
    use sw_devices::stream_at;
    use wire_weaver::by_path::item_at;
    use ww_si::exact_units::UnitTable as _;
    use ww_si::units::{Item, Per, Second, Volt};
    use ww_si::{AnyQuantityOwned, Index, MarkerId, SIExprOwned, Unit as _, Watt};

    /// The symbol of the unit a reading in `unit` is described with.
    fn symbol(unit: SIExprOwned) -> String {
        let described = OwnKind::Reading(unit).described().expect("a known unit");
        let id = MarkerId { crate_name: "sw_live", name: super::READING_UNIT };
        described.api.unit(id).expect("the API lists it").names.symbol.to_owned()
    }

    #[test]
    fn each_kind_names_its_property() {
        let kinds = [OwnKind::Power, OwnKind::Level, OwnKind::Reading(SIExprOwned::from(Volt::EXPR))];
        let names = kinds.map(|kind| {
            let described = kind.described().expect("a known unit");
            let stream = kind.stream("meter.power", Index::<Item, u32>::new(3));
            assert_eq!(stream.path[..2], [VALUE, 3], "the fourth value");
            let found = stream_at(&described.api, stream.name.clone(), stream.path.clone(), Vec::new()).expect("the API holds together");
            assert_eq!(found.expect("a host can observe it").feed, stream.feed);
            item_at(&described.api, &stream.path).expect("a property").ident.clone()
        });
        assert_eq!(names, ["power", "level", "reading"]);
    }

    #[test]
    fn a_reading_is_described_in_its_own_unit() {
        assert_eq!(symbol(SIExprOwned::from(Volt::EXPR)), "V");
        assert_eq!(symbol(SIExprOwned::from(<Per<Volt, Second>>::EXPR)), "V/s");
        let hash = |unit| OwnKind::Reading(unit).described().expect("a known unit").hash;
        assert_ne!(hash(SIExprOwned::from(Volt::EXPR)), hash(SIExprOwned::from(Second::EXPR)));
    }

    #[test]
    fn no_number_is_no_value() {
        let reading = |volts: f32| OwnValue::Reading(Box::new(AnyQuantityOwned::from(ww_si::Volt::base(volts))));
        assert!(OwnKind::of(reading(1.5)).is_some());
        assert_eq!(OwnKind::of(reading(f32::NAN)), None);
        assert_eq!(OwnKind::of(OwnValue::Power(Watt::base(f32::INFINITY))), None);
    }
}
