//! Which tracks of a run a decoder reads, and what its own are called.

use crate::banked::ticks_held;
use crate::pass::DecodeError;
use eventfull_core::ItemsOwned;
use sw_can_items::{CAN_BUS_DIMENSION, CAN_LABEL};
use sw_capture::eventfull_store::TrackSnapshot;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Captures, DEVICE_DIMENSION, RunId, TrackId};
use sw_decode_api::{ItemType, Port};
use sw_items::i2c::{BUS_DIMENSION, I2C_LABEL};
use sw_items::spi::SPI_LABEL;
use sw_items::tape::FILE_DIMENSION;
use sw_lines::LINE_BATCH_PATH;
use ww_si::Count;
use ww_si::units::{Channel, Item};
use ww_tape::samples::Scalar;
use ww_tape::{TrackDefOwned, TrackKindOwned};

/// The dimension of a decoder's tracks that tells them from another's: the attachment, `decoder-1`, or for a decoder made
/// from a file that one and what it reads, `files/can/engine.dbc of nb0 can[0].rx`.
pub const DECODER_DIMENSION: &str = "decoder";

/// The dimension of a decoder's tracks that names the output: `messages`.
pub const OUTPUT_DIMENSION: &str = "output";

/// A source a decoder reads: a stream or a bus of the device under a role, a track read from a file ([file_source]), or an
/// output of another decoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// The role, `pw0`, or the name of the decoder that wrote it, `decoder-1`.
    pub role: String,
    /// The path of the stream or the bus in the device's API, `i2c[0]`, or the name of the decoder's output.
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
        if !may_hold(def, &port.item) || is_held_output(def) {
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

/// How many items `tracks` of `run` hold while the run is still written; `None` once it closed, and changes no more.
///
/// # Errors
///
/// [DecodeError::Store] when the store does not read.
pub fn items_held(captures: &Captures, run: RunId, tracks: &[TrackId]) -> Result<Option<Count<Item, u64>>, DecodeError> {
    let Some(live) = captures.store().snapshot()?.runs.remove(&run) else {
        return Ok(None);
    };
    // a series is read by the samples it holds, an event track by its items
    let samples = tracks.iter().filter_map(|track| live.series.get(track)).map(|open| open.samples().end);
    let held = tracks.iter().filter_map(|track| live.tracks.get(track)).map(TrackSnapshot::len).chain(samples);
    let mut held = Count::new(held.fold(0_u64, u64::saturating_add));
    let described = captures.store().described(run)?;
    for track in tracks {
        // and a bank by its ticks, which the snapshot does not tell
        if described.track_by_id(*track).is_some_and(is_bank) {
            held = held.saturating_add(ticks_held(captures.store(), (run, *track))?.len());
        }
    }
    Ok(Some(held))
}

/// The role of the sources that are tracks read from files.
pub const FILE_ROLE: &str = "file";
/// Longest path of a source, as the commands take it.
const PATH_MAX: usize = 128;

/// The source that `track` of `run` is, for a decoder that is to read just that track; `None` for a track that names neither
/// a device nor a file nor a decoder, which no decoder can be attached to.
///
/// # Errors
///
/// [DecodeError::Store] when the run does not read.
pub fn source_of_track(captures: &Captures, run: RunId, track: TrackId) -> Result<Option<Source>, DecodeError> {
    Ok(captures.store().described(run)?.track_by_id(track).and_then(source_of))
}

/// The decoder and the output that `def` names, for a track as a decoder writes it: what is made of such a track has more
/// dimensions.
pub fn decoded_by(def: &TrackDefOwned) -> Option<(&str, &str)> {
    let [decoder, output] = def.dimensions.as_slice() else {
        return None;
    };
    (decoder.name == DECODER_DIMENSION && output.name == OUTPUT_DIMENSION).then_some((&*decoder.value, &*output.value))
}

/// Whether `def` is an output of a decoder whose values hold until the next: it repeats them, so it is no row of messages.
fn is_held_output(def: &TrackDefOwned) -> bool {
    decoded_by(def).is_some() && def.repeat.state().is_some()
}

/// Whether `def` is one of `sources`.
pub fn is_source(def: &TrackDefOwned, sources: &[Source]) -> bool {
    source_of(def).is_some_and(|source| sources.contains(&source))
}

/// The source of a track: by the device, the stream or the bus that `def` names, by the file it was read from, or by the
/// decoder that wrote it; `None` for one of none of them, and for the sound of a file.
fn source_of(def: &TrackDefOwned) -> Option<Source> {
    if let Some((decoder, output)) = decoded_by(def) {
        return Some(Source { role: decoder.to_owned(), path: output.to_owned() });
    }
    let value = |name: &str| def.dimensions.iter().find(|dimension| dimension.name == name).map(|dimension| &dimension.value);
    let Some(role) = value(DEVICE_DIMENSION) else {
        let is_sound = matches!(def.items, ItemsOwned::Numbers { .. });
        return value(FILE_DIMENSION)
            .filter(|_| !is_sound || is_levels(&def.items))
            .map(|file| file_source(&def.label, file));
    };
    let path = if def.label == I2C_LABEL || def.label == SPI_LABEL {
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

/// Whether the items of `def` may be of type `wanted`: a track that names no type may hold it, and the decoder tells.
fn may_hold(def: &TrackDefOwned, wanted: &ItemType) -> bool {
    match &def.items {
        ItemsOwned::ShrinkWrap(item) | ItemsOwned::WireWeaver { item: Some(item), .. } => {
            item.krate.crate_id.as_str() == wanted.krate && item.path.as_str() == wanted.path
        }
        ItemsOwned::WireWeaver { item: None, .. } => true,
        _ => channels_of(def).is_some() && wanted.path == LINE_BATCH_PATH,
    }
}

/// How many channels a decoder can read off `def`: those of a series of bits, or the wires of all signals of a bank, counted
/// through in the order of the signals. `None` for a track that holds no levels.
#[must_use]
pub fn channels_of(def: &TrackDefOwned) -> Option<Count<Channel, u16>> {
    let channels = match &def.kind {
        TrackKindOwned::Series(series) if is_levels(&def.items) => series.channels.0,
        TrackKindOwned::Levels(levels) => levels.signals.iter().fold(0, |wires: u32, signal| wires.saturating_add(signal.width.0)),
        _ => return None,
    };
    Some(Count::new(u16::try_from(channels).unwrap_or(u16::MAX)))
}

/// Whether `def` is a bank of digital signals.
const fn is_bank(def: &TrackDefOwned) -> bool {
    matches!(def.kind, TrackKindOwned::Levels(_))
}

/// Whether `items` are the levels of digital lines.
fn is_levels(items: &ItemsOwned) -> bool {
    matches!(items, ItemsOwned::Numbers { element, .. } if element.scalar() == Scalar::Bool)
}
