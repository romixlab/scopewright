//! A device stream, or an observed property, as a track: its key and layout from the device's API, its items as the device sent them.

use crate::DeviceOrigin;
use crate::batched::TimedEntries;
use crate::stamp::stamp_of;
use eventfull_time::Tick;
use std::sync::Arc;
use sw_clock::Stamp;
use sw_devices::{DeviceStream, ElementKey, Feed, StreamsError, item_type_at, stream_at};
use wire_weaver::shrink_wrap::{self, SerializeShrinkWrapOwned as _};
use wire_weaver::ww_api::prelude::UNib32;
use ww_self::{ApiBundleOwned, TypeLocationOwned, TypeOwned};
use ww_si::Second;
use ww_tape::{
    ClockNum, DimensionOwned, Ends, EventsDef, ItemsOwned, KeySegmentOwned, TrackDefOwned, TrackKindOwned, TrackNum, TrackRepeat,
    TypeRefOwned,
};
use ww_tape_bundle::{LayoutError, NamePathError, StreamKind, key_in_bundle, stream_layout};

/// The dimension of a device track that names the device's role.
pub const DEVICE_DIMENSION: &str = "device";

/// The dimension of a device track that names the module it is of, with its version: two modules never share a track.
pub const MODULE_DIMENSION: &str = "module";

/// What the items of a track are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackShape {
    /// Instants.
    Points,
    /// Items with a start and an end.
    Spans,
    /// Numbers over time.
    Series,
    /// Values that hold until the next one.
    State,
}

/// A stream or an observed property of a device under a role.
#[derive(Clone, Debug)]
pub struct DeviceSource {
    /// The device's role.
    pub role: String,
    /// The device's API.
    pub api: Arc<ApiBundleOwned>,
    /// The hash that names that API; empty when the device tells none.
    pub hash: Vec<u8>,
    /// The stream in it.
    pub stream: DeviceStream,
    /// Where each of its items ends, which the API does not tell: its track is then one of spans.
    pub extent: Option<Extent>,
    /// The module of the device whose API `api` is, with its version: `cast 1.2.0`. `None` for the device's own API.
    pub module: Option<String>,
    /// The device it comes from, as it was when the recording began; `None` where the bench does not know it.
    pub origin: Option<DeviceOrigin>,
}

/// The flag of an item whose end its stream's [Extent] estimated: the device did not measure it.
pub const END_ESTIMATED: u32 = 1;

/// Where an item ends, and whether that was measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    /// The tick it ends at.
    pub at: Tick,
    /// The device did not measure it: it follows from what the item's stream is taken to be.
    pub estimated: bool,
}

/// Where an item ends that starts at a tick, from its value and the device time of its first unit, when the stream
/// tells one; `None` where the item gives no end.
type EndOf = dyn Fn(&[u8], Option<&Second>, Tick) -> Option<End> + Send + Sync;

/// How long each item of a stream lasts, as a part of the app that knows its items tells. Its track keeps
/// [END_ESTIMATED] in an item's flags.
#[derive(Clone)]
pub struct Extent(Arc<EndOf>);

impl Extent {
    /// The extent `end_of` gives: for an item's bytes, its head time if it has one, and the tick it starts at, where
    /// it ends.
    pub fn new(end_of: impl Fn(&[u8], Option<&Second>, Tick) -> Option<End> + Send + Sync + 'static) -> Self {
        Self(Arc::new(end_of))
    }

    /// Where the item `value` that starts at `start` ends, never before it, and its flags; `None` for an instant.
    pub(crate) fn end(&self, value: &[u8], head: Option<&Second>, start: Tick) -> Option<(Tick, u32)> {
        let end = (self.0)(value, head, start)?;
        Some((end.at.max(start), if end.estimated { END_ESTIMATED } else { 0 }))
    }
}

impl core::fmt::Debug for Extent {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Extent")
    }
}

/// The hash that names the API bundle `bytes` in a run.
pub fn bundle_hash(bytes: &[u8]) -> Vec<u8> {
    ww_self::hash::api_hash(bytes).to_vec()
}

impl DeviceSource {
    /// The source of the track `def` of a run that names the device's API by hash, as it was recorded: `api` is the one
    /// the run carries. `None` for a track of no device, or one whose API has nothing to record there.
    ///
    /// # Errors
    ///
    /// [StreamsError] when the API does not hold together.
    pub fn stored(def: &TrackDefOwned, api: Arc<ApiBundleOwned>) -> Result<Option<Self>, StreamsError> {
        let role = def.dimensions.iter().find(|dimension| dimension.name == DEVICE_DIMENSION);
        let (Some(role), ItemsOwned::WireWeaver { bundle, path, keys, .. }) = (role, &def.items) else {
            return Ok(None);
        };
        let path = path.iter().map(|id| id.0).collect();
        let keys = keys.iter().map(|key| ElementKey { at: key.at.0 as usize, key: key.bytes.clone() }).collect();
        let stream = stream_at(&api, def.label.clone(), path, keys)?;
        Ok(stream.map(|stream| Self {
            role: role.value.clone(),
            hash: bundle.clone(),
            api,
            stream,
            extent: None,
            module: def
                .dimensions
                .iter()
                .find(|dimension| dimension.name == MODULE_DIMENSION)
                .map(|module| module.value.clone()),
            origin: None,
        }))
    }

    /// How its items are stamped with the device's time, if they are.
    pub fn stamp(&self) -> Option<Stamp> {
        stamp_of(&self.api, &self.stream.path)
    }

    /// How its entries split into their time and value, for a timed batched stream.
    pub fn timed_entries(&self) -> Option<TimedEntries> {
        TimedEntries::of(&self.api, &self.stream.path)
    }

    /// The type of its items as the device's API states it, by name or not.
    pub fn value_type(&self) -> Option<&TypeOwned> {
        item_type_at(&self.api, &self.stream.path)
    }

    /// The type of its items, where it has a name on a stable wire line, as its track names it.
    pub fn item_type(&self) -> Option<TypeRefOwned> {
        item_type(&self.api, &self.hash, &self.stream.path)
    }

    /// What its items are, as the device's API lays them out; instants where it does not tell.
    pub fn shape(&self) -> TrackShape {
        if self.extent.is_some() {
            return TrackShape::Spans;
        }
        if self.is_property() {
            return if self.stream.series {
                TrackShape::Series
            } else {
                TrackShape::State
            };
        }
        match stream_layout(&self.api, &self.stream.path).map(|layout| layout.kind) {
            Ok(StreamKind::State { .. }) => TrackShape::State,
            Ok(StreamKind::Series { .. }) => TrackShape::Series,
            Ok(StreamKind::Events(EventsDef { ends: Ends::Spans, .. })) => TrackShape::Spans,
            Ok(StreamKind::Events(_)) | Err(_) => TrackShape::Points,
        }
    }

    /// Whether it is a property the device lets a host observe.
    fn is_property(&self) -> bool {
        matches!(self.stream.feed, Feed::Property { .. })
    }

    /// How its items repeat and lie on its track. A property's number is a sample at the time it was taken or came;
    /// any other value of a property holds until the next.
    fn layout(&self) -> Result<(TrackRepeat, EventsDef), LayoutError> {
        let instants = EventsDef { ends: Ends::Instants, flags: false };
        if self.is_property() {
            let repeat = if self.stream.series {
                TrackRepeat::Stream
            } else {
                TrackRepeat::STATE
            };
            return Ok((repeat, instants));
        }
        Ok(match stream_layout(&self.api, &self.stream.path)?.kind {
            StreamKind::State { flags } => (TrackRepeat::STATE, EventsDef { ends: Ends::Instants, flags }),
            StreamKind::Events(_) if self.extent.is_some() => (TrackRepeat::Stream, EventsDef { ends: Ends::Spans, flags: true }),
            StreamKind::Events(events) => (TrackRepeat::Stream, events),
            // The API states no period, so a sample is an item at its arrival.
            StreamKind::Series { .. } => (TrackRepeat::Stream, instants),
        })
    }

    /// The device's API as a run carries it, and the hash of those bytes, which names it there: another than the
    /// device's where the API was completed since the device told it.
    ///
    /// # Errors
    ///
    /// [DeviceTrackError::Bundle] when the API does not encode.
    pub fn bundle(&self) -> Result<(Vec<u8>, Vec<u8>), DeviceTrackError> {
        let bytes = self.api.to_ww_bytes_owned().map_err(DeviceTrackError::Bundle)?;
        Ok((bundle_hash(&bytes), bytes))
    }

    /// The definition of its track, number `number` of a run, on clock `clock` of the run, its API named by `hash`.
    ///
    /// # Errors
    ///
    /// [DeviceTrackError] when the API does not tell the track.
    pub fn def(&self, number: u32, clock: u32, hash: &[u8]) -> Result<TrackDefOwned, DeviceTrackError> {
        let Self { role, api, stream, module, .. } = self;
        let keys: Vec<(usize, &[u8])> = stream.keys.iter().map(|key| (key.at, key.key.as_slice())).collect();
        let key = key_in_bundle(api, &stream.path, &keys).map_err(DeviceTrackError::Name)?;
        let (repeat, kind) = self.layout().map_err(DeviceTrackError::Layout)?;
        let krate = api
            .crate_version(api.root.crate_idx.0)
            .map_err(|e| DeviceTrackError::Name(NamePathError::Crate(e)))?;
        Ok(TrackDefOwned {
            number: TrackNum::new(number),
            key,
            clock: ClockNum::new(clock),
            dimensions: core::iter::once((DEVICE_DIMENSION, role))
                .chain(module.as_ref().map(|module| (MODULE_DIMENSION, module)))
                .map(|(name, value)| DimensionOwned { name: name.into(), value: value.clone() })
                .collect(),
            items: ItemsOwned::WireWeaver {
                api: krate.clone(),
                bundle: hash.to_vec(),
                path: stream.path.iter().copied().map(UNib32).collect(),
                keys: stream.keys.iter().map(key_segment).collect::<Result<_, _>>()?,
                item: item_type(api, hash, &stream.path),
                wire: api.wire,
            },
            label: stream.name.clone(),
            repeat,
            kind: TrackKindOwned::Events(kind),
            owner: [0; 32],
            relations: Vec::new(),
            defined_twice: false,
        })
    }
}

fn key_segment(key: &sw_devices::ElementKey) -> Result<KeySegmentOwned, DeviceTrackError> {
    let at = u32::try_from(key.at).map_err(DeviceTrackError::Position)?;
    Ok(KeySegmentOwned { at: UNib32(at), bytes: key.key.clone() })
}

/// The type of the items at `path`, where it has a name on a stable wire line: a tape refuses a type of `w0`. A
/// primitive, or an instance of a generic type, is told by the path alone.
fn item_type(api: &ApiBundleOwned, hash: &[u8], path: &[u32]) -> Option<TypeRefOwned> {
    let TypeOwned::OutOfLine { type_idx } = item_type_at(api, path)? else {
        return None;
    };
    let TypeLocationOwned::InLine { ty, crate_idx } = api.types.get(usize::try_from(type_idx.0).ok()?)? else {
        return None;
    };
    let path = match ty {
        TypeOwned::Struct(ty) if ty.instance_of.is_none() => ty.qualified_name(),
        TypeOwned::Enum(ty) if ty.instance_of.is_none() => ty.qualified_name(),
        _ => return None,
    };
    let wire = api.crate_wire(crate_idx.0).filter(|wire| !wire.is_design_line())?;
    let krate = api.crate_version(crate_idx.0).ok()?.clone();
    Some(TypeRefOwned { bundle: hash.to_vec(), krate, path, wire: Some(wire) })
}

/// A device stream has no track.
#[derive(Debug)]
pub enum DeviceTrackError {
    /// The device's API does not name the stream.
    Name(NamePathError),
    /// The device's API does not tell how the stream is laid out.
    Layout(LayoutError),
    /// The device's API does not encode.
    Bundle(shrink_wrap::Error),
    /// A key stands past the positions a path has.
    Position(core::num::TryFromIntError),
}

impl core::fmt::Display for DeviceTrackError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            DeviceTrackError::Name(_) => f.write_str("the device's API does not name the stream"),
            DeviceTrackError::Layout(_) => f.write_str("the device's API does not tell the stream's layout"),
            DeviceTrackError::Bundle(_) => f.write_str("the device's API does not encode"),
            DeviceTrackError::Position(_) => f.write_str("a key stands past the end of the stream's path"),
        }
    }
}

impl core::error::Error for DeviceTrackError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            DeviceTrackError::Name(e) => Some(e),
            DeviceTrackError::Layout(e) => Some(e),
            DeviceTrackError::Bundle(e) => Some(e),
            DeviceTrackError::Position(e) => Some(e),
        }
    }
}
