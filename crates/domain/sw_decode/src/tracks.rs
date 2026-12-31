//! Which tracks of a run a decoder reads, and what its own are called.

use crate::pass::DecodeError;
use eventfull_core::{FactRef, ItemsOwned, ProjectState};
use sw_capture::eventfull_store::TrackSnapshot;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Captures, DEVICE_DIMENSION, RunId, TrackId, runs_on_timeline};
use sw_decode_api::{ItemType, Port};
use sw_items::can::{CAN_BUS_DIMENSION, CAN_LABEL};
use sw_items::i2c::{BUS_DIMENSION, I2C_LABEL};
use sw_items::tape::FILE_DIMENSION;
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::TrackDefOwned;

/// The dimension of a decoder's tracks that tells them from another's: the attachment, `decoder-1`, or for a decoder made
/// from a file that one and what it reads, `files/can/engine.dbc of nb0 can[0].rx`.
pub const DECODER_DIMENSION: &str = "decoder";

/// The dimension of a decoder's tracks that names the output: `messages`.
pub const OUTPUT_DIMENSION: &str = "output";

/// A source a decoder reads: a stream or a bus of the device under a role, or a track read from a file ([file_source]).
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
        let def = described.tracks.values().find(|def| source_of(def).as_ref() == Some(source));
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
    Ok(captures.store().described(run)?.tracks.values().filter_map(source_of).collect())
}

/// The runs on the timeline of `captures` that a decoder called `label` wrote as `name` ([Recipe::name](crate::Recipe)); none
/// of a compared project, and none that something else made of them.
///
/// # Errors
///
/// [DecodeError::Store] when a run does not read.
pub fn runs_of(captures: &Captures, (label, name): (&str, &str)) -> Result<Vec<RunId>, DecodeError> {
    let store = captures.store();
    let state = store.project().state();
    let mut found = Vec::new();
    for run in runs_on_timeline(store, &state).filter(|run| !is_compared(&state, *run)) {
        let described = store.described(run)?;
        if described.tracks.values().any(|def| is_output_of(def, (label, name))) {
            found.push(run);
        }
    }
    Ok(found)
}

/// Whether `run` came with a project that is compared with this one.
fn is_compared(state: &ProjectState, run: RunId) -> bool {
    let all = FactRef { run, ordinal: 0 }..=FactRef { run, ordinal: u64::MAX };
    state.puts.range(all).any(|(_, put)| put.from.is_some())
}

/// Whether `def` is as a decoder writes it: what is made of its track has more dimensions.
fn is_output_of(def: &TrackDefOwned, (label, name): (&str, &str)) -> bool {
    let [decoder, output] = def.dimensions.as_slice() else {
        return false;
    };
    def.label == label && decoder.name == DECODER_DIMENSION && decoder.value == name && output.name == OUTPUT_DIMENSION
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

/// The role of the sources that are tracks read from files.
pub const FILE_ROLE: &str = "file";
/// Longest path of a source, as the commands take it.
const PATH_MAX: usize = 128;

/// The source of a track: by the device, the stream or the bus that `def` names, or by the file it was read from; `None`
/// for one of neither, and for the sound of a file.
fn source_of(def: &TrackDefOwned) -> Option<Source> {
    let value = |name: &str| def.dimensions.iter().find(|dimension| dimension.name == name).map(|dimension| &dimension.value);
    let Some(role) = value(DEVICE_DIMENSION) else {
        let is_sound = matches!(def.items, ItemsOwned::Numbers { .. });
        return value(FILE_DIMENSION).filter(|_| !is_sound).map(|file| file_source(&def.label, file));
    };
    let path = if def.label == I2C_LABEL {
        value(BUS_DIMENSION)?
    } else if def.label == CAN_LABEL {
        value(CAN_BUS_DIMENSION)?
    } else {
        &def.label
    };
    Some(Source { role: role.clone(), path: path.clone() })
}

/// The source that is the track `label` read from `file`: `Packets[dump.pcap]`, the name cut where it is too long.
pub fn file_source(label: &str, file: &str) -> Source {
    let room = PATH_MAX.saturating_sub(label.len() + 2);
    let file = file.get(..file.floor_char_boundary(room)).unwrap_or(file);
    Source { role: FILE_ROLE.to_owned(), path: format!("{label}[{file}]") }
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
