//! What a device sends that a recording can keep, found by walking its introspected API: its streams and the properties
//! it lets a host observe. Each has its readable path, the path a request takes, and whether a recording can open it.

use crate::clock::now_method;
use std::sync::Arc;
use sw_tree::{Hole, hole_of};
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, item_at};
use wire_weaver::call::{Error, ErrorKind};
use wire_weaver::ww_api::prelude::{DeserializeShrinkWrapOwned, ShrinkWrapError, UNib32};
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_self::keys::KEY;
use ww_self::{
    ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned, ArgumentOwned, FieldsValueOwned, PropertyAccess, SeriesShape,
    TrackLayout, TypeOwned, ValueOwned,
};
use ww_si::Count;
use ww_si::units::Item;

/// Most streams listed of one device.
pub const STREAMS_MAX: usize = 256;

/// Most observable properties listed of one device; the others are counted in [DeviceStreams::left_out].
pub const PROPERTIES_MAX: usize = 256;

/// Most elements of one array walked.
pub const ELEMENTS_MAX: usize = 256;

/// Most levels of a device's API walked, each element of an array counted.
pub const LEVELS_MAX: usize = 1_024;

/// Longest path of a stream as text, what a source's path on the wire takes.
pub const PATH_MAX: usize = sw_api::sw_api_types::SOURCE_PATH_MAX;

/// Deepest level walked, the root being the first: an API that contains itself ends here.
pub const DEPTH_MAX: usize = 8;

/// Most parts of one device's API told as missing from its list; the first ones are kept.
pub const GAPS_MAX: usize = 32;

/// How often an array is asked for its elements: a page that is starting, or a busy device, misses an answer.
const READS_MAX: usize = 3;

/// The type of the one argument a recording fills in, and the crate that declares it: which edges of a pin to send.
const EDGES: (&str, &str) = ("ww_gpio", "IoPinEnabledEvents");

/// Why a recording cannot open a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// Opening it takes arguments without a default, and what to pass is the person's choice.
    Arguments,
    /// The device's API has no stable wire version, so its items could not be read back later.
    WireLine,
}

impl core::fmt::Display for Blocked {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Arguments => "the stream opens only with arguments",
            Self::WireLine => "the device's API has no stable wire version",
        })
    }
}

/// The key of one element of a keyed array: what names the element wherever it sits in the array.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElementKey {
    /// Where the element's index stands in the path.
    pub at: usize,
    /// The key as the device encodes it.
    pub key: Vec<u8>,
}

/// How a device gives the items of a [DeviceStream].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Feed {
    /// It is a stream: opened at its path.
    #[default]
    Stream,
    /// It is a property: observed at its level, each item its value after a change.
    Property {
        /// The device can send every sample it takes, each with its own time (`+batched`).
        batched: bool,
    },
}

/// One stream of a device, or one property it lets a host observe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceStream {
    /// Its path in the device's API as a person reads it: `console[0].received`.
    pub name: String,
    /// The path of a request: item ids, an array's index after the array's id.
    pub path: Vec<u32>,
    /// The keys of the elements of keyed arrays on the path, in the order of the path.
    pub keys: Vec<ElementKey>,
    /// How the device gives its items.
    pub feed: Feed,
    /// Its items are samples of numbers, not events: a stream marked `#[track(series)]`, a property that is a number.
    pub series: bool,
    /// Why a recording cannot open it; `None` when it can.
    pub blocked: Option<Blocked>,
    /// What a recording opens it with, encoded; empty for a stream that opens without arguments.
    pub arguments: Vec<u8>,
}

impl DeviceStream {
    /// Whether the device measures it: samples of numbers, or a property the device takes in samples, such as the
    /// voltage and the current of a power meter in one value.
    pub fn is_measured(&self) -> bool {
        self.series || matches!(self.feed, Feed::Property { batched: true })
    }
}

/// A part of a device's API whose streams are not in the list.
#[derive(Debug)]
pub struct Gap {
    /// Its path as a person reads it, cut to [PATH_MAX].
    pub name: String,
    /// Why its streams are not listed.
    pub why: StreamsError,
}

/// The streams and observable properties of one device, with the API they were found in.
#[derive(Debug)]
pub struct DeviceStreams {
    /// The device's API.
    pub api: Arc<ApiBundleOwned>,
    /// Its streams and observable properties, in the order of their paths.
    pub streams: Vec<DeviceStream>,
    /// How many observable properties are not in the list: those past [PROPERTIES_MAX], or with a path longer than
    /// [PATH_MAX].
    pub left_out: Count<Item, u64>,
    /// The parts that could not be read, at most [GAPS_MAX]; everything else is listed.
    pub gaps: Vec<Gap>,
    /// The path of the method that tells the device's time, `ww_timebase::Clock`'s `now`; `None` without a clock.
    pub clock: Option<Vec<u32>>,
}

/// The streams of a device could not be listed.
#[derive(Debug)]
pub enum StreamsError {
    /// The device does not describe its API: introspection is off, or nothing is mounted.
    NoApi,
    /// This app does not know the definition of the part.
    Undefined(Hole),
    /// The API does not hold together, such as a trait it names and does not list.
    Api(String),
    /// The API is larger than a list of its streams may be.
    TooLarge {
        /// What there is too much of.
        what: &'static str,
        /// The most allowed.
        max: usize,
    },
    /// The device did not tell which elements an array has.
    Device(Error),
    /// The device's answer about an array's elements does not decode.
    Decode(ShrinkWrapError),
}

impl core::fmt::Display for StreamsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoApi => f.write_str("the device does not describe its API"),
            Self::Undefined(hole) => hole.fmt(f),
            Self::Api(why) => write!(f, "the device's API does not hold together: {why}"),
            Self::TooLarge { what, max } => write!(f, "the device's API has more than {max} {what}"),
            Self::Device(_) => f.write_str("the device did not tell the elements of an array"),
            Self::Decode(e) => write!(f, "the device's answer about an array does not decode: {e:?}"),
        }
    }
}

impl core::error::Error for StreamsError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Device(e) => Some(e),
            Self::NoApi | Self::Undefined(_) | Self::Api(_) | Self::TooLarge { .. } | Self::Decode(_) => None,
        }
    }
}

/// A level still to walk, with the path that reached it.
struct Level<'a> {
    level: &'a ApiLevelOwned,
    /// The items this device leaves out.
    omitted: &'a [UNib32],
    place: Place,
    depth: usize,
}

/// Where a level or an item stands in a device's API.
#[derive(Clone, Default)]
struct Place {
    name: String,
    path: Vec<u32>,
    keys: Vec<ElementKey>,
}

impl Place {
    /// `item` of the level here.
    fn item(&self, item: &ApiItemOwned) -> Self {
        let name = if self.name.is_empty() {
            item.ident.clone()
        } else {
            format!("{}.{}", self.name, item.ident)
        };
        let mut path = self.path.clone();
        path.push(item.id.0);
        Self { name, path, keys: self.keys.clone() }
    }

    /// Element `index` of the array here, named by `key` where the array is keyed.
    fn element(&self, index: UNib32, key: Option<Vec<u8>>) -> Self {
        let mut place = self.clone();
        place.name = format!("{}[{}]", self.name, index.0);
        place.keys.extend(key.map(|key| ElementKey { at: self.path.len(), key }));
        place.path.push(index.0);
        place
    }
}

/// Lists the streams `device` serves and the properties it lets a host observe, reading for `cx` which elements its arrays have.
///
/// A part that is broken, too large or does not answer is one of [DeviceStreams::gaps] and hides nothing else.
///
/// # Errors
///
/// [StreamsError::NoApi] when the device does not describe its API.
pub async fn device_streams(device: &(impl ByPath + ?Sized), cx: &CallContext) -> Result<DeviceStreams, StreamsError> {
    let api = device.api().ok_or(StreamsError::NoApi)?;
    let mut walk = Walk::new(&api);
    while let Some(at) = walk.next_level() {
        let present = at.level.items.iter().filter(|item| !at.omitted.contains(&item.id));
        for item in present.filter(|item| leads_to_streams(item)) {
            match places(device, cx, &at, item).await {
                Ok(places) => places.into_iter().for_each(|place| walk.take(item, place, at.depth + 1)),
                Err(why) => walk.miss(at.place.item(item).name, why),
            }
        }
    }
    let Walk { mut streams, properties, left_out, gaps, clock, .. } = walk;
    streams.extend(properties);
    streams.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(DeviceStreams { api, streams, left_out, gaps, clock })
}

/// A walk over an API: the streams and the clock found, and the levels still to walk.
struct Walk<'a> {
    api: &'a ApiBundleOwned,
    todo: Vec<Level<'a>>,
    walked: usize,
    streams: Vec<DeviceStream>,
    properties: Vec<DeviceStream>,
    left_out: Count<Item, u64>,
    gaps: Vec<Gap>,
    clock: Option<Vec<u32>>,
}

impl<'a> Walk<'a> {
    fn new(api: &'a ApiBundleOwned) -> Self {
        let root = Level {
            level: &api.root,
            omitted: api.root_omitted.as_deref().unwrap_or_default(),
            place: Place::default(),
            depth: 1,
        };
        Self {
            api,
            todo: vec![root],
            walked: 0,
            streams: Vec::new(),
            properties: Vec::new(),
            left_out: Count::new(0),
            gaps: Vec::new(),
            clock: None,
        }
    }

    /// The next level to walk; past [LEVELS_MAX] the rest is a gap.
    fn next_level(&mut self) -> Option<Level<'a>> {
        let next = self.todo.pop()?;
        if self.walked >= LEVELS_MAX {
            self.todo.clear();
            self.miss(next.place.name, StreamsError::TooLarge { what: "levels", max: LEVELS_MAX });
            return None;
        }
        self.walked += 1;
        Some(next)
    }

    /// Notes that what `name` holds is not listed.
    fn miss(&mut self, mut name: String, why: StreamsError) {
        if self.gaps.len() < GAPS_MAX {
            name.truncate(name.floor_char_boundary(PATH_MAX));
            self.gaps.push(Gap { name, why });
        }
    }

    /// Takes `item` at `place`, `depth` levels down: a level to walk, a stream, or an observable property.
    /// One that cannot be taken is a gap.
    fn take(&mut self, item: &'a ApiItemOwned, place: Place, depth: usize) {
        let name = place.name.clone();
        if let Err(why) = self.try_take(item, place, depth) {
            self.miss(name, why);
        }
    }

    fn try_take(&mut self, item: &'a ApiItemOwned, place: Place, depth: usize) -> Result<(), StreamsError> {
        if let Some(level) = level_of(self.api, item, &place, depth)? {
            if let Some(now) = now_method(self.api, level.level) {
                self.clock = Some([place.path.as_slice(), &[now]].concat());
            }
            self.todo.push(level);
            return Ok(());
        }
        if observed(item).is_some() {
            if self.properties.len() >= PROPERTIES_MAX || place.name.len() > PATH_MAX {
                self.left_out = Count::new(self.left_out.get().saturating_add(1));
            } else {
                self.properties.extend(stream(self.api, item, place)?);
            }
            return Ok(());
        }
        let found = stream(self.api, item, place)?;
        if self.streams.len() >= STREAMS_MAX {
            return Err(StreamsError::TooLarge { what: "streams", max: STREAMS_MAX });
        }
        self.streams.extend(found);
        Ok(())
    }
}

/// Whether an item is a stream the device sends, a property it lets a host observe, or a level that may hold one.
fn leads_to_streams(item: &ApiItemOwned) -> bool {
    match &item.kind {
        ApiItemKindOwned::Stream { is_up, .. } => *is_up,
        ApiItemKindOwned::StreamFn { .. } | ApiItemKindOwned::Trait { .. } => true,
        ApiItemKindOwned::Property { .. } => observed(item).is_some(),
        _ => false,
    }
}

/// How `item` is observed; `None` for one that is no property, or that a host only reads. An array of properties has
/// no observation.
fn observed(item: &ApiItemOwned) -> Option<Feed> {
    let ApiItemKindOwned::Property { access, batched, .. } = &item.kind else {
        return None;
    };
    let observe = matches!(access, PropertyAccess::ReadOnly { observe: true } | PropertyAccess::ReadWrite { observe: true });
    (observe && !item.is_array()).then_some(Feed::Property { batched: batched.is_some() })
}

/// The type of what the item at `path` of `api` sends: a stream's items, a property's values; `None` for any other.
pub fn item_type_at<'a>(api: &'a ApiBundleOwned, path: &[u32]) -> Option<&'a TypeOwned> {
    match &item_at(api, path)?.kind {
        ApiItemKindOwned::Stream { ty, .. } | ApiItemKindOwned::StreamFn { ty, .. } | ApiItemKindOwned::Property { ty, .. } => Some(ty),
        _ => None,
    }
}

/// The stream or the observable property at `path` of `api`, named `name`, its keyed elements told by `keys`: the one a
/// recording kept, without a device to ask. `None` when a host can record nothing there.
///
/// # Errors
///
/// [StreamsError] when the API does not hold together.
pub fn stream_at(api: &ApiBundleOwned, name: String, path: Vec<u32>, keys: Vec<ElementKey>) -> Result<Option<DeviceStream>, StreamsError> {
    match item_at(api, &path) {
        Some(item) => stream(api, item, Place { name, path, keys }),
        None => Ok(None),
    }
}

/// The property at `path` of `api`, named `name`, as a stream of the values that a host reads of it again and again: for one
/// that the device does not let be observed. `None` for any item that has no value to read. A recording does not take it.
pub fn readings_at(api: &ApiBundleOwned, name: &str, path: Vec<u32>) -> Option<DeviceStream> {
    let item = item_at(api, &path)?;
    let ApiItemKindOwned::Property { ty, access, .. } = &item.kind else {
        return None;
    };
    let is_read = !matches!(access, PropertyAccess::WriteOnly) && !item.is_array() && name.len() <= PATH_MAX;
    is_read.then(|| DeviceStream {
        name: name.to_owned(),
        path,
        keys: Vec::new(),
        feed: Feed::Property { batched: false },
        series: is_number(api, ty),
        blocked: None,
        arguments: Vec::new(),
    })
}

/// Whether `ty` is one number, with a unit or without: a yes or no is none.
fn is_number(api: &ApiBundleOwned, ty: &TypeOwned) -> bool {
    !matches!(ty, TypeOwned::Bool) && matches!(api.series_shape(ty), Ok(SeriesShape::Channels(1)))
}

/// Where `item` of the level `at` stands: one place, or one per element of an array.
async fn places(
    device: &(impl ByPath + ?Sized),
    cx: &CallContext,
    at: &Level<'_>,
    item: &ApiItemOwned,
) -> Result<Vec<Place>, StreamsError> {
    let place = at.place.item(item);
    if !item.is_array() {
        return Ok(vec![place]);
    }
    let answer = match read(device, cx, &place.path).await {
        Ok(answer) => answer.into_bytes().map_err(StreamsError::Device)?,
        // An optional array this device leaves out has no elements.
        Err(e) if e.kind() == ErrorKind::Unimplemented => return Ok(Vec::new()),
        Err(e) => return Err(StreamsError::Device(e)),
    };
    let elements = ValidIndicesOwned::from_ww_bytes_owned(&answer).map_err(StreamsError::Decode)?;
    let elements: Vec<UNib32> = elements.iter().take(ELEMENTS_MAX + 1).map(UNib32).collect();
    if elements.len() > ELEMENTS_MAX {
        return Err(StreamsError::TooLarge { what: "elements in one array", max: ELEMENTS_MAX });
    }
    let keys = keys_of(at, item).map(|keys| at.place.item(keys).path);
    let mut places = Vec::with_capacity(elements.len());
    for index in elements {
        let key = match &keys {
            Some(keys) => Some(element_key(device, cx, keys, index).await?),
            None => None,
        };
        places.push(place.element(index, key));
    }
    Ok(places)
}

/// The device's answer to a read at `path`, asked again, at most [READS_MAX] times in all, while it is late or busy.
async fn read(device: &(impl ByPath + ?Sized), cx: &CallContext, path: &[u32]) -> Result<PathAnswer, Error> {
    let mut answer = device.request(cx, path, PathOp::Read).await;
    for _again in 1..READS_MAX {
        match &answer {
            Err(e) if matches!(e.kind(), ErrorKind::DeadlineExceeded | ErrorKind::Overloaded) => {
                answer = device.request(cx, path, PathOp::Read).await;
            }
            _ => break,
        }
    }
    answer
}

/// The companion of the level `at` that keeps the keys of `array`; `None` for an array without keys.
fn keys_of<'a>(at: &Level<'a>, array: &ApiItemOwned) -> Option<&'a ApiItemOwned> {
    let level = at.level;
    level
        .items
        .iter()
        .find(|item| matches!(&item.kind, ApiItemKindOwned::Keys { of, .. } if *of == array.id))
}

/// The key of element `index`, from the companion at `keys`.
async fn element_key(device: &(impl ByPath + ?Sized), cx: &CallContext, keys: &[u32], index: UNib32) -> Result<Vec<u8>, StreamsError> {
    let path = [keys, &[KEY, index.0]].concat();
    let answer = read(device, cx, &path).await.map_err(StreamsError::Device)?;
    answer.into_bytes().map_err(StreamsError::Device)
}

/// The level a trait item opens, within [DEPTH_MAX]; `None` for an item that is no level.
fn level_of<'a>(api: &'a ApiBundleOwned, item: &'a ApiItemOwned, place: &Place, depth: usize) -> Result<Option<Level<'a>>, StreamsError> {
    let ApiItemKindOwned::Trait { trait_idx, omitted } = &item.kind else {
        return Ok(None);
    };
    if depth > DEPTH_MAX {
        return Err(StreamsError::TooLarge { what: "levels one in another", max: DEPTH_MAX });
    }
    if let Some(hole) = hole_of(item, api) {
        return Err(StreamsError::Undefined(hole));
    }
    let level = api.get_trait(trait_idx.0).map_err(|e| StreamsError::Api(e.to_string()))?;
    let omitted = omitted.as_deref().unwrap_or_default();
    Ok(Some(Level { level, omitted, place: place.clone(), depth }))
}

/// `item` as a stream or an observable property at `place`; `None` for one that is neither.
fn stream(api: &ApiBundleOwned, item: &ApiItemOwned, place: Place) -> Result<Option<DeviceStream>, StreamsError> {
    let tracked = || {
        let track = item.meta.as_ref().and_then(|meta| meta.track.as_ref());
        track.is_some_and(|track| track.layout == TrackLayout::Series)
    };
    let mut arguments = Vec::new();
    let (feed, series, opens) = match &item.kind {
        ApiItemKindOwned::Stream { is_up: true, .. } => (Feed::Stream, tracked(), None),
        ApiItemKindOwned::StreamFn { args, .. } => {
            let missing = args.iter().any(|arg| arg.default.is_none());
            let filled = if missing { every_edge(api, args) } else { Some(Vec::new()) };
            let opens = filled.is_none().then_some(Blocked::Arguments);
            arguments = filled.unwrap_or_default();
            (Feed::Stream, tracked(), opens)
        }
        ApiItemKindOwned::Property { ty, .. } => match observed(item) {
            Some(feed) => (feed, is_number(api, ty), None),
            None => return Ok(None),
        },
        _ => return Ok(None),
    };
    let Place { name, path, keys } = place;
    if name.len() > PATH_MAX {
        return Err(StreamsError::TooLarge { what: "bytes in a stream's path", max: PATH_MAX });
    }
    let unstable = api.wire.is_none_or(|wire| wire.is_design_line()).then_some(Blocked::WireLine);
    let blocked = unstable.or(opens);
    Ok(Some(DeviceStream { name, path, keys, feed, series, blocked, arguments }))
}

/// The arguments that open a pin's edges for a recording: rising and falling, none of the device's own events. `None`
/// for a stream that takes anything else.
fn every_edge(api: &ApiBundleOwned, args: &[ArgumentOwned]) -> Option<Vec<u8>> {
    let [arg] = args else { return None };
    let TypeOwned::Struct(taken) = arg.ty.get_in_line(api).ok()? else {
        return None;
    };
    if (api.crate_name(taken.crate_idx.0).ok()?, taken.ident.as_str()) != EDGES {
        return None;
    }
    let mut value = ValueOwned::default(&arg.ty, api).ok()?;
    let ValueOwned::Struct { fields: FieldsValueOwned::Named(fields), .. } = &mut value else {
        return None;
    };
    for edge in ["rising", "falling"] {
        let (_, on) = fields.iter_mut().find(|(name, _)| name == edge)?;
        *on = ValueOwned::Bool(true);
    }
    ValueOwned::ser_args_dyn(&[value], args, api).ok()
}
