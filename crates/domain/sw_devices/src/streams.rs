//! The streams a device serves, found by walking its introspected API: each with its readable path, the path a request
//! takes, the type of its items, and whether a recording can open it.

use std::sync::Arc;
use wire_weaver::by_path::{ByPath, PathOp};
use wire_weaver::call::{Error, ErrorKind};
use wire_weaver::ww_api::prelude::{DeserializeShrinkWrapOwned, ShrinkWrapError, UNib32};
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned, Delivery, TrackLayout};

/// Most streams listed of one device.
pub const STREAMS_MAX: usize = 256;

/// Most elements of one array walked.
pub const ELEMENTS_MAX: usize = 256;

/// Most levels of a device's API walked, each element of an array counted.
pub const LEVELS_MAX: usize = 1_024;

/// Longest path of a stream as text, what a source's path on the wire takes.
pub const PATH_MAX: usize = sw_api::sw_api_types::SOURCE_PATH_MAX;

/// Deepest level walked, the root being the first: an API that contains itself ends here.
pub const DEPTH_MAX: usize = 8;

/// Why a recording cannot open a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// Counted or reliable, which a request by path does not open yet.
    // TODO(TL-3): open counted, reliable and batched streams once wire_weaver serves them by path.
    Positioned,
    /// Sent in batches, which a request by path does not open yet.
    Batched,
    /// Opening it takes arguments without a default.
    Arguments,
    /// The device's API has no stable wire version, so its items could not be read back later.
    WireLine,
}

impl core::fmt::Display for Blocked {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Positioned => "a counted or reliable stream cannot be opened by path yet",
            Self::Batched => "a batched stream cannot be opened by path yet",
            Self::Arguments => "the stream opens only with arguments",
            Self::WireLine => "the device's API has no stable wire version",
        })
    }
}

/// One stream of a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceStream {
    /// Its path in the device's API as a person reads it: `uart[0].received`.
    pub name: String,
    /// The path of a request: item ids, an array's index after the array's id.
    pub path: Vec<u32>,
    /// Its items are samples of numbers (`#[track(series)]`), not events.
    pub series: bool,
    /// Why a recording cannot open it; `None` when it can.
    pub blocked: Option<Blocked>,
}

/// The streams of one device, with the API they were found in.
#[derive(Clone, Debug)]
pub struct DeviceStreams {
    /// The device's API.
    pub api: Arc<ApiBundleOwned>,
    /// Its streams, in the order of their paths.
    pub streams: Vec<DeviceStream>,
}

/// The streams of a device could not be listed.
#[derive(Debug)]
pub enum StreamsError {
    /// The device does not describe its API: introspection is off, or nothing is mounted.
    NoApi,
    /// The API does not hold together, such as a trait it names and leaves out.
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
            Self::NoApi | Self::Api(_) | Self::TooLarge { .. } | Self::Decode(_) => None,
        }
    }
}

/// A level still to walk, with the path that reached it.
struct Level<'a> {
    level: &'a ApiLevelOwned,
    /// The items this device leaves out.
    omitted: &'a [UNib32],
    name: String,
    path: Vec<u32>,
    depth: usize,
}

/// Lists the streams `device` serves, reading for `cx` which elements its arrays have.
///
/// # Errors
///
/// [StreamsError] when the device does not describe its API, describes one too large or broken, or does not answer.
pub async fn device_streams(device: &(impl ByPath + ?Sized), cx: &CallContext) -> Result<DeviceStreams, StreamsError> {
    let api = device.api().ok_or(StreamsError::NoApi)?;
    let mut walk = Walk::new(&api);
    while let Some(at) = walk.next_level()? {
        let present = at.level.items.iter().filter(|item| !at.omitted.contains(&item.id));
        for item in present.filter(|item| leads_to_streams(&item.kind)) {
            for (name, path) in places(device, cx, &at, item).await? {
                walk.take(item, name, path, at.depth + 1)?;
            }
        }
    }
    let mut streams = walk.streams;
    streams.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(DeviceStreams { api, streams })
}

/// A walk over an API: the streams found and the levels still to walk.
struct Walk<'a> {
    api: &'a ApiBundleOwned,
    todo: Vec<Level<'a>>,
    walked: usize,
    streams: Vec<DeviceStream>,
}

impl<'a> Walk<'a> {
    fn new(api: &'a ApiBundleOwned) -> Self {
        let root = Level {
            level: &api.root,
            omitted: api.root_omitted.as_deref().unwrap_or_default(),
            name: String::new(),
            path: Vec::new(),
            depth: 1,
        };
        Self { api, todo: vec![root], walked: 0, streams: Vec::new() }
    }

    fn next_level(&mut self) -> Result<Option<Level<'a>>, StreamsError> {
        let next = self.todo.pop();
        self.walked += usize::from(next.is_some());
        if self.walked > LEVELS_MAX {
            return Err(StreamsError::TooLarge { what: "levels", max: LEVELS_MAX });
        }
        Ok(next)
    }

    /// Takes `item` at `path`, `depth` levels down: a level to walk, or a stream.
    fn take(&mut self, item: &'a ApiItemOwned, name: String, path: Vec<u32>, depth: usize) -> Result<(), StreamsError> {
        if let Some(level) = level_of(self.api, item, &name, &path, depth)? {
            self.todo.push(level);
            return Ok(());
        }
        self.streams.extend(stream(self.api, item, name, path)?);
        if self.streams.len() > STREAMS_MAX {
            return Err(StreamsError::TooLarge { what: "streams", max: STREAMS_MAX });
        }
        Ok(())
    }
}

/// Whether an item is a stream the device sends, or a level that may hold one.
fn leads_to_streams(kind: &ApiItemKindOwned) -> bool {
    matches!(
        kind,
        ApiItemKindOwned::Stream { is_up: true, .. } | ApiItemKindOwned::StreamFn { .. } | ApiItemKindOwned::Trait { .. }
    )
}

/// The names and paths `item` of the level `at` stands at: one, or one per element of an array.
async fn places(
    device: &(impl ByPath + ?Sized),
    cx: &CallContext,
    at: &Level<'_>,
    item: &ApiItemOwned,
) -> Result<Vec<(String, Vec<u32>)>, StreamsError> {
    let name = if at.name.is_empty() {
        item.ident.clone()
    } else {
        format!("{}.{}", at.name, item.ident)
    };
    let mut path = at.path.clone();
    path.push(item.id.0);
    if !item.is_array() {
        return Ok(vec![(name, path)]);
    }
    let answer = match device.request(cx, &path, PathOp::Read).await {
        Ok(answer) => answer.into_bytes().map_err(StreamsError::Device)?,
        // An optional array this device leaves out has no elements.
        Err(e) if e.kind() == ErrorKind::Unimplemented => return Ok(Vec::new()),
        Err(e) => return Err(StreamsError::Device(e)),
    };
    let elements = ValidIndicesOwned::from_ww_bytes_owned(&answer).map_err(StreamsError::Decode)?;
    let place = |index: u32| {
        let mut path = path.clone();
        path.push(index);
        (format!("{name}[{index}]"), path)
    };
    let places: Vec<_> = elements.iter().take(ELEMENTS_MAX + 1).map(place).collect();
    if places.len() > ELEMENTS_MAX {
        return Err(StreamsError::TooLarge { what: "elements in one array", max: ELEMENTS_MAX });
    }
    Ok(places)
}

/// The level a trait item opens, within [DEPTH_MAX]; `None` for an item that is no level.
fn level_of<'a>(
    api: &'a ApiBundleOwned,
    item: &'a ApiItemOwned,
    name: &str,
    path: &[u32],
    depth: usize,
) -> Result<Option<Level<'a>>, StreamsError> {
    let ApiItemKindOwned::Trait { trait_idx, omitted } = &item.kind else {
        return Ok(None);
    };
    if depth > DEPTH_MAX {
        return Err(StreamsError::TooLarge { what: "levels one in another", max: DEPTH_MAX });
    }
    let level = api.get_trait(trait_idx.0).map_err(|e| StreamsError::Api(e.to_string()))?;
    let omitted = omitted.as_deref().unwrap_or_default();
    Ok(Some(Level {
        level,
        omitted,
        name: name.to_owned(),
        path: path.to_vec(),
        depth,
    }))
}

/// `item` as a stream at `path`; `None` for one that is none.
fn stream(api: &ApiBundleOwned, item: &ApiItemOwned, name: String, path: Vec<u32>) -> Result<Option<DeviceStream>, StreamsError> {
    let opens = match &item.kind {
        ApiItemKindOwned::Stream { is_up: true, .. } => None,
        ApiItemKindOwned::StreamFn { delivery, args, batched, .. } => {
            if batched.is_some() {
                Some(Blocked::Batched)
            } else if *delivery != Delivery::Plain {
                Some(Blocked::Positioned)
            } else {
                args.iter().any(|arg| arg.default.is_none()).then_some(Blocked::Arguments)
            }
        }
        _ => return Ok(None),
    };
    if name.len() > PATH_MAX {
        return Err(StreamsError::TooLarge { what: "bytes in a stream's path", max: PATH_MAX });
    }
    let unstable = api.wire.is_none_or(|wire| wire.is_design_line()).then_some(Blocked::WireLine);
    let series = item
        .meta
        .as_ref()
        .and_then(|meta| meta.track.as_ref())
        .is_some_and(|track| track.layout == TrackLayout::Series);
    Ok(Some(DeviceStream { name, path, series, blocked: unstable.or(opens) }))
}
