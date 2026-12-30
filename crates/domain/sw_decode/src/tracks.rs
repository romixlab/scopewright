//! Which tracks of a run a decoder reads, and what its own are called.

use crate::pass::DecodeError;
use eventfull_core::{DimensionOwned, ItemsOwned};
use sw_capture::eventfull_store::TrackSnapshot;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Captures, DEVICE_DIMENSION, RunId, TrackId};
use sw_decode_api::{ItemType, Port};
use sw_items::can::{CAN_BUS_DIMENSION, CAN_LABEL};
use sw_items::i2c::{BUS_DIMENSION, I2C_LABEL};
use ww_si::Count;
use ww_si::units::Item;

/// The dimension of a decoder's tracks that names the attachment: `decoder-1`.
pub const DECODER_DIMENSION: &str = "decoder";

/// The dimension of a decoder's tracks that names the output: `messages`.
pub const OUTPUT_DIMENSION: &str = "output";

/// A source a decoder reads: a stream or a bus of the device under a role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// The role: `pw0`.
    pub role: String,
    /// The path of the stream or the bus in the device's API: `i2c[0]`.
    pub path: String,
}

/// The tracks of `run` that hold `sources`, one for each of `ports`; `None` when the run lacks one of them.
///
/// # Errors
///
/// [DecodeError::WrongItems] when a track says that its items are of another type than its port's,
/// [DecodeError::Store] when the run does not read.
pub fn find_inputs(captures: &Captures, run: RunId, (ports, sources): (&[Port], &[Source])) -> Result<Option<Vec<TrackId>>, DecodeError> {
    let described = captures.store().described(run)?;
    let mut found = Vec::new();
    for (port, source) in ports.iter().zip(sources) {
        let def = described
            .tracks
            .values()
            .find(|def| source_of(&def.label, &def.dimensions).as_ref() == Some(source));
        let Some(def) = def else { return Ok(None) };
        if !may_hold(&def.items, &port.item) {
            return Err(DecodeError::WrongItems { port: port.name.clone().into_owned() });
        }
        found.push(track_def_id(def));
    }
    Ok(Some(found))
}

/// The sources whose tracks `run` has, in the order of its tracks.
///
/// # Errors
///
/// [DecodeError::Store] when the run does not read.
pub fn sources_of(captures: &Captures, run: RunId) -> Result<Vec<Source>, DecodeError> {
    Ok(captures
        .store()
        .described(run)?
        .tracks
        .values()
        .filter_map(|def| source_of(&def.label, &def.dimensions))
        .collect())
}

/// How many items `tracks` of `run` hold while the run is still written; `None` once it closed, and changes no more.
///
/// # Errors
///
/// [DecodeError::Store] when the store does not read.
pub fn items_held(captures: &Captures, run: RunId, tracks: &[TrackId]) -> Result<Option<Count<Item, u64>>, DecodeError> {
    let Some(live) = captures.store().snapshot()?.runs.remove(&run) else {
        return Ok(None);
    };
    let held = tracks.iter().filter_map(|track| live.tracks.get(track)).map(TrackSnapshot::len);
    Ok(Some(Count::new(held.fold(0_u64, u64::saturating_add))))
}

/// The source of a track, by the device, the stream or the bus its `label` and `dimensions` name; `None` for one of no
/// device.
fn source_of(label: &str, dimensions: &[DimensionOwned]) -> Option<Source> {
    let value = |name: &str| dimensions.iter().find(|dimension| dimension.name == name).map(|dimension| dimension.value.clone());
    let role = value(DEVICE_DIMENSION)?;
    let path = if label == I2C_LABEL {
        value(BUS_DIMENSION)?
    } else if label == CAN_LABEL {
        value(CAN_BUS_DIMENSION)?
    } else {
        label.to_owned()
    };
    Some(Source { role, path })
}

/// Whether `items` may be of type `wanted`: a track that names no type may hold it, and the decoder tells.
fn may_hold(items: &ItemsOwned, wanted: &ItemType) -> bool {
    match items {
        ItemsOwned::ShrinkWrap(item) | ItemsOwned::WireWeaver { item: Some(item), .. } => {
            item.krate.crate_id.as_str() == wanted.krate && item.path.as_str() == wanted.path
        }
        ItemsOwned::WireWeaver { item: None, .. } => true,
        _ => false,
    }
}
