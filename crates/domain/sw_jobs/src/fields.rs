//! The fields of a track's events that read as numbers, under the names a person and an agent see: what a filter, the
//! filter of a rate and a heat map take (TL-17, TL-263, TL-264).
//!
//! `capture.items` shows a field without what wraps the event: the variant of an event that is an enum, the value of a
//! stamped one. eventfull reads a field by its whole path. `path_of` finds the one for the other. A script names the
//! values of its items itself, so its names are found in the items.

use crate::work::{Host, settings_refused};
use eventfull_field::numbers_of;
use std::sync::Arc;
use sw_api_types::TrackRef;
use sw_capture::ClockPlace;
use sw_capture::eventfull_store::{Described, Store};
use sw_items::script::{FieldValueOwned, SCRIPT_ITEM_PATH, ScriptFieldOwned, ScriptItemOwned};
use sw_reader::{ALL_TIME, ReadError, TrackReader, TrackSource};
use sw_session_api::SessionError;
use wire_weaver::call::{CallError, Error};
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_api::ww_error::DETAIL_TEXT_BYTES_MAX;
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::{ItemsOwned, TrackDefOwned};

/// The first items of a script's track whose names are read.
const NAMED_ITEMS_MAX: Count<Item, u16> = Count::new(4096);
/// Most items of a track that may have come late.
const LATE_MAX: usize = 65_536;

/// A field of a track's events that reads as a number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventField {
    /// Its name, as a filter takes it.
    pub name: String,
    /// The unit its number is in, without a prefix; empty for a plain number.
    pub unit: String,
    /// Whether it is a yes or no, read as 1 and 0.
    pub is_flag: bool,
}

/// The fields of the events of `track`, in the order of their type, or of the items that name them.
///
/// # Errors
///
/// A [CallError] for a track the session does not hold, one that holds no events, or items the store cannot read.
pub fn of<H: Host>(session: &H, track: TrackRef) -> Result<Vec<EventField>, CallError<SessionError>> {
    let store = Arc::clone(session.tapes().captures().store());
    let unknown = || CallError::Api(SessionError::Lookup { lookup: sw_api_types::LookupError::UnknownTrack });
    let described = store.described(track.run).ok();
    let (run, def) = described
        .and_then(|run| Some((run.clone(), run.track_by_id(track.track)?.clone())))
        .ok_or_else(unknown)?;
    if !crate::follows(&store, (track.run, track.track)) {
        return Err(CallError::Api(SessionError::NotEvents));
    }
    if is_named_by_script(&def) {
        return Ok(in_items(session, &store, track).map_err(|error| Error::internal(error.to_string()))?);
    }
    Ok(in_type(session, &run, &def))
}

/// The path eventfull reads the field `name` of the events of `input` by.
///
/// A script's track without an item names none, and takes any name.
///
/// # Errors
///
/// A [CallError] that lists the fields there are, for a name that is none of them or that several end with.
pub(crate) fn path_of<H: Host>(session: &H, input: TrackRef, name: &str) -> Result<String, CallError<SessionError>> {
    // a track that is none, or holds no events, is refused as the analysis begins
    let Ok(fields) = of(session, input) else {
        return Ok(name.to_owned());
    };
    if fields.is_empty() || fields.iter().any(|field| field.name == name) {
        return Ok(name.to_owned());
    }
    let mut ends_so = fields
        .iter()
        .filter(|field| !name.is_empty() && field.name.strip_suffix(name).is_some_and(|before| before.ends_with('.')));
    match (ends_so.next(), ends_so.next()) {
        (Some(only), None) => Ok(only.name.clone()),
        _ => Err(no_field(name, &fields)),
    }
}

/// The answer to `name`, no one field of `fields`: their names, where a refusal has room for all of them.
fn no_field(name: &str, fields: &[EventField]) -> CallError<SessionError> {
    let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
    let text = format!("no field `{name}`: {}", names.join(", "));
    if text.len() <= DETAIL_TEXT_BYTES_MAX {
        settings_refused(&text)
    } else {
        CallError::Api(SessionError::NoField)
    }
}

/// Whether the items of `def` name their values themselves.
fn is_named_by_script(def: &TrackDefOwned) -> bool {
    matches!(&def.items, ItemsOwned::ShrinkWrap(ty) if ty.krate.crate_id == sw_items::ITEMS_CRATE && ty.path == SCRIPT_ITEM_PATH)
}

/// The fields of the type of the items of `def`; none for a type nothing at hand defines.
fn in_type<H: Host>(session: &H, run: &Described, def: &TrackDefOwned) -> Vec<EventField> {
    let snapshots = session.snapshots();
    let numbers = numbers_of(def, &run.bundles, &|version| snapshots.and_then(|resolver| resolver.snapshot(version)));
    let fields = numbers.unwrap_or_default().into_iter().map(|number| EventField {
        name: number.path,
        unit: number.unit.map(|unit| unit.symbol).unwrap_or_default(),
        is_flag: number.is_bool,
    });
    fields.collect()
}

/// The numbers and flags the first items of `track` name, in the order they come up.
fn in_items<H: Host>(session: &H, store: &Arc<Store>, track: TrackRef) -> Result<Vec<EventField>, ReadError> {
    let source = source_of(session, store, track)?;
    let Some(reader) = TrackReader::open(&source, track.track, ClockPlace::SESSION, LATE_MAX)? else {
        return Ok(Vec::new());
    };
    let mut fields: Vec<EventField> = Vec::new();
    for item in reader.items(&ALL_TIME)?.take(usize::from(NAMED_ITEMS_MAX.get())) {
        let Ok(item) = ScriptItemOwned::from_ww_bytes_owned(&item?.payload) else {
            continue;
        };
        for field in item.values.iter().filter_map(number_in) {
            if fields.iter().all(|known| known.name != field.name) {
                fields.push(field);
            }
        }
    }
    Ok(fields)
}

/// Where the items of `track` are read: a run still written has them in its writer's memory alone.
fn source_of<H: Host>(session: &H, store: &Arc<Store>, track: TrackRef) -> Result<TrackSource, ReadError> {
    let written = session.tapes().run(track.run).and_then(|(_, run)| run.snapshot());
    Ok(match written {
        Some(run) => TrackSource::Written { run, cache: Arc::clone(store.cache()) },
        None => TrackSource::Stored { run: track.run, held: Box::new(store.read_relations(track.run)?) },
    })
}

/// The field a value of an item is, where it reads as a number.
fn number_in(field: &ScriptFieldOwned) -> Option<EventField> {
    let (unit, is_flag) = match &field.value {
        FieldValueOwned::Flag(_) => ("", true),
        FieldValueOwned::Integer { unit, .. } | FieldValueOwned::Number { unit, .. } => (unit.as_str(), false),
        FieldValueOwned::Text(_) | FieldValueOwned::Unknown(_) => return None,
    };
    Some(EventField {
        name: field.name.as_str().to_owned(),
        unit: unit.to_owned(),
        is_flag,
    })
}
