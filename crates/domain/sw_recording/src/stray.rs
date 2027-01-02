//! The recordings of a session that are on no tape (REC-24), and the tape each gets.
//!
//! A run is a recording when it was computed from no other run and holds the stream or the bus of a device, the acts of
//! a bench, or the take of a sound card or a camera. The result of an analysis names what it read, and the tracks of a decoder, a script
//! or a table name no device.

use crate::host::RecordedSession;
use crate::marks;
use std::collections::BTreeSet;
use sw_api_types::{RunId, SessionTime, TAPE_NAME_MAX, TapeId};
use sw_capture::eventfull_store::describe::{Described, track_def_id};
use sw_capture::eventfull_store::{Store, StoreError};
use sw_capture::{Captures, DEVICE_DIMENSION, StoreNote, Tick, TickSpan};
use sw_items::act::WHO_LABEL;
use sw_items::i2c::I2C_LABEL;
use sw_items::spi::SPI_LABEL;
use sw_items::tape::{FILE_NAME_MAX, TapeKind, is_date};
use sw_session::{Adopted, TapeError, made_shape};
use sw_session_api::{STRAYS_MAX, StrayRunOwned};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The name of a run that holds acts alone.
const ACTS: &str = "Acts";

/// A recording on no tape.
struct Stray {
    /// What it was recorded from.
    name: String,
    found: Adopted,
}

/// The recordings of `session` on no tape, the earliest first, those of an unknown time last; at most [STRAYS_MAX].
///
/// # Errors
///
/// [TapeError::Capture] when the store cannot be read.
pub fn listed<S: RecordedSession>(session: &S) -> Result<Vec<StrayRunOwned>, TapeError> {
    let (captures, runs) = off_tapes(session)?;
    let zero = captures.session().wall_zero();
    let mut found: Vec<StrayRunOwned> = runs.into_iter().filter_map(|run| told(&captures, zero, stray(&captures, run)?)).collect();
    found.sort_by_key(|stray| (stray.start.is_none(), stray.start, stray.run));
    found.truncate(STRAYS_MAX);
    Ok(found)
}

/// Puts recording `run` of `session`, one on no tape, on a tape of its own named after its source.
///
/// # Errors
///
/// [TapeError::Unknown] for any other run, else as [Tapes::adopt](sw_session::Tapes::adopt).
pub fn adopt<S: RecordedSession>(session: &S, run: RunId) -> Result<TapeId, TapeError> {
    let (captures, runs) = off_tapes(session)?;
    let found = if runs.contains(&run) { stray(&captures, run) } else { None };
    let Stray { name, found } = found.ok_or(TapeError::Unknown)?;
    let name = MaxLen::new(sw_actors::clipped(&name, TAPE_NAME_MAX)).ok();
    let now = session.clock().now();
    session.change_tapes(|tapes| tapes.adopt(found, now, name))
}

/// The captures of `session` and its closed runs on no tape. The tapes are locked for no longer.
fn off_tapes<S: RecordedSession>(session: &S) -> Result<(Captures, Vec<RunId>), TapeError> {
    let tapes = session.tapes();
    Ok((tapes.captures().clone(), tapes.off_tapes()?))
}

/// `stray` as the session lists it, its time 0 at `zero` in UTC.
fn told(captures: &Captures, zero: Tick, stray: Stray) -> Option<StrayRunOwned> {
    let Stray { name, found: Adopted { run, clock, span, .. } } = stray;
    let placed = captures.placement().place(clock).map(|place| place.span_to_session(span));
    let start = placed.map(|placed| SessionTime::new(Nanos::new(placed.start().0)));
    let began = start.map(|start| Nanos::new(zero.0.saturating_add(start.raw())));
    let length = placed.unwrap_or(span);
    Some(StrayRunOwned {
        run,
        name: MaxLen::new(sw_actors::clipped(&name, TAPE_NAME_MAX)).ok()?,
        start,
        began: began.filter(is_date),
        length: Nanos::new(length.end().0.saturating_sub(length.start().0)),
    })
}

/// Run `run` of `captures` as a recording; `None` for the result of an analysis, a run without an item, and one that
/// does not read, which is logged.
fn stray(captures: &Captures, run: RunId) -> Option<Stray> {
    read(captures, run).unwrap_or_else(|error| {
        marks::stray_not_read(&error);
        None
    })
}

fn read(captures: &Captures, run: RunId) -> Result<Option<Stray>, StoreError> {
    let store = captures.store();
    let record = store.run_record(run)?;
    if !record.inputs.is_empty() {
        return Ok(None);
    }
    let described = store.described(run)?;
    // late items are on the tracks of the run they came late for
    if described.notes.iter().any(|note| matches!(note, StoreNote::Backfill { .. })) {
        return Ok(None);
    }
    let card = sw_sound::card_of(&record).map(|card| (if card.device.is_empty() { card.name } else { card.device }, TapeKind::File));
    let camera = || sw_camera_take::camera_of(&record).map(|name| (name, TapeKind::File));
    let Some((name, kind)) = card.or_else(camera).or_else(|| of_devices(&described)) else {
        return Ok(None);
    };
    let own: BTreeSet<_> = described.own_tracks().collect();
    let defs: Vec<_> = described.tracks.values().filter(|def| !own.contains(&track_def_id(def))).collect();
    let clocks = defs.iter().filter_map(|def| described.clocks.get(&def.clock.0.0));
    let names = store.clock_names();
    // as the captures place a run: by its first clock that stands somewhere, else its first
    let mut clocks: Vec<_> = clocks.map(|clock| names.name(run, clock.key())).collect();
    let placement = captures.placement();
    clocks.sort_by_key(|clock| placement.place(*clock).is_none());
    let tracks: Vec<_> = defs.iter().map(|def| track_def_id(def)).collect();
    let (Some(clock), Some(span)) = (clocks.first().copied(), written(store, run, &tracks)?) else {
        return Ok(None);
    };
    let file = (kind == TapeKind::File)
        .then(|| MaxLen::new(sw_actors::clipped(&name, FILE_NAME_MAX)).ok())
        .flatten();
    Ok(Some(Stray { name, found: Adopted { run, kind, tracks, clock, span, file } }))
}

/// The roles of the devices whose streams or buses `described` holds, else that it holds acts, and how it is listed;
/// `None` for a run of neither.
fn of_devices(described: &Described) -> Option<(String, TapeKind)> {
    let mut roles = BTreeSet::new();
    let (mut streams, mut acts) = (false, false);
    for def in described.tracks.values() {
        let dimension = |name: &str| def.dimensions.iter().find(|held| held.name == name).map(|held| held.value.as_str());
        if made_shape(dimension).is_some() {
            continue;
        }
        acts |= def.label == WHO_LABEL;
        if let Some(role) = dimension(DEVICE_DIMENSION) {
            roles.insert(role.to_owned());
            // the calls on a bus are acts of the bench
            streams |= def.label != I2C_LABEL && def.label != SPI_LABEL;
        }
    }
    let kind = if streams { TapeKind::Recording } else { TapeKind::Bench };
    if roles.is_empty() {
        return acts.then(|| (ACTS.to_owned(), kind));
    }
    Some((roles.into_iter().collect::<Vec<_>>().join(", "), kind))
}

/// From the first item of `tracks` of run `run` to the end of their last; `None` without an item.
fn written(store: &Store, run: RunId, tracks: &[sw_capture::TrackId]) -> Result<Option<TickSpan>, StoreError> {
    let held = store.read_run(run)?;
    let mut span: Option<(i64, i64)> = None;
    for track in tracks {
        let chain = held.chain_of(*track);
        let (first, end) = (chain.first_chunk(*track)?, chain.sealed_end(*track)?.latest_end);
        if let (Some(first), Some(end)) = (first, end) {
            let (from, to) = span.unwrap_or((first.first_tick, end));
            span = Some((from.min(first.first_tick), to.max(end)));
        }
    }
    Ok(span.and_then(|(from, to)| TickSpan::new(Tick(from), Tick(to))))
}
