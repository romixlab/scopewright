//! The numbers of the project that a joint can be bound to: those of the tracks that a device wrote or a file holds.

use std::collections::HashSet;
use sw_api_types::{FieldRefOwned, RoleOwned, SourceRefOwned, TrackId};
use sw_capture::eventfull_store::{LaneTrack, TrackFacts};
use sw_commands::{Commands, TrackFields};
use sw_fields_ui::{COLUMN_HAS_NO_TIME, DraggedField, FieldKind};
use sw_poses_api::NumberPickOwned;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// Most numbers a list offers.
pub(crate) const OFFERS_MAX: Count<Item, u32> = Count::new(2_000);
/// Why a track is not taken that belongs to no device and no file.
const NO_DEVICE: &str = "This track belongs to no device and no file, and a joint is bound to one of them and a path in it.";
/// Why a state or a text is not taken.
const WORDS: &str = "It is a state or a text: a joint takes numbers.";
/// Why a track is not taken whose name no command holds.
const LONG_NAME: &str = "The name of this track is longer than a binding holds.";
/// Why a field of a track that is gone is not taken.
const GONE: &str = "The project does not have this track any more.";

/// A number of a track, by the track's device, or its file, and its path.
pub(crate) type Named = (SourceRefOwned, NumberPickOwned);

/// A number of a track.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Offer {
    /// As it is listed: the device, the track, the number.
    pub(crate) name: String,
    pub(crate) source: SourceRefOwned,
    pub(crate) number: NumberPickOwned,
    /// The symbol of its unit; empty where the track tells none.
    pub(crate) unit: String,
}

/// The numbers a joint can be bound to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Offers {
    /// By their names.
    pub(crate) list: Vec<Offer>,
    /// More than [OFFERS_MAX] are there: the last tracks are left out.
    pub(crate) is_cut: bool,
}

/// Reads the numbers of the tracks of the project shown. It may wait for the disk, so it runs off the window's thread.
///
/// # Errors
///
/// The project does not read.
pub(crate) fn read(commands: &Commands) -> Result<Offers, String> {
    let tracks = commands.captures().lanes().map_err(|why| why.to_string())?;
    let mut offers = Offers::default();
    let mut seen = HashSet::new();
    for facts in tracks.facts().filter(|facts| facts.project.is_none()) {
        let Ok(source) = source_of(facts) else { continue };
        for (number, unit) in numbers(commands.held_fields(facts.id), || commands.samples_unit(facts.id)) {
            let offer = Offer {
                name: name(&source, &number),
                source: source.clone(),
                number,
                unit,
            };
            if offers.list.len() >= OFFERS_MAX.get() as usize {
                offers.is_cut = true;
                break;
            }
            // each take of a device has a track of its own, and a binding takes them all
            if seen.insert((offer.source.clone(), offer.number.clone())) {
                offers.list.push(offer);
            }
        }
    }
    offers.list.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(offers)
}

fn name(source: &SourceRefOwned, number: &NumberPickOwned) -> String {
    crate::rows::source_text(source, number)
}

/// The device of a track, or else its file, and its path there.
fn source_of(facts: &TrackFacts) -> Result<SourceRefOwned, &'static str> {
    let device = facts.dimensions.iter().find(|(name, _)| name == sw_capture::DEVICE_DIMENSION);
    let Some((_, role)) = device else {
        let dimension = |name: &str| facts.dimensions.iter().find(|(own, _)| own == name).map(|(_, value)| value.as_str());
        return sw_poses::InFile::of(dimension, &facts.label).map(|file| file.source).ok_or(NO_DEVICE);
    };
    let role = MaxLen::new(role.clone()).ok().ok_or(LONG_NAME)?;
    let path = MaxLen::new(facts.label.clone()).ok().ok_or(LONG_NAME)?;
    Ok(SourceRefOwned { role: RoleOwned(role), path })
}

/// The numbers among `fields`, each with its unit; `of_samples` tells that of a series.
fn numbers(fields: TrackFields, of_samples: impl FnOnce() -> String) -> Vec<(NumberPickOwned, String)> {
    match fields {
        TrackFields::Items(fields) => {
            let numbers = fields.iter().filter(|field| field.shows == sw_api::sw_session_api::FieldShows::Number);
            numbers
                .filter_map(|field| Some((field_number(field.path.as_str())?, field.unit.as_str().to_owned())))
                .collect()
        }
        TrackFields::Samples(channels) => {
            let unit = of_samples();
            (0..channels).map(|channel| (NumberPickOwned::Channel(Index::new(channel)), unit.clone())).collect()
        }
        TrackFields::None => Vec::new(),
    }
}

/// The number at `path` in an item; `None` for a path longer than a binding holds.
fn field_number(path: &str) -> Option<NumberPickOwned> {
    if path.is_empty() {
        return Some(NumberPickOwned::Whole);
    }
    MaxLen::new(path.to_owned()).ok().map(NumberPickOwned::Field)
}

/// What a joint is bound to by a drop of `field`.
///
/// # Errors
///
/// Why it is bound to nothing by it.
pub(crate) fn of_field(commands: &Commands, field: &DraggedField) -> Result<Named, &'static str> {
    match field.kind {
        FieldKind::Column => return Err(COLUMN_HAS_NO_TIME),
        FieldKind::Words => return Err(WORDS),
        FieldKind::Number(_) | FieldKind::Samples => {}
    }
    let (track, path) = track_of(field).ok_or(COLUMN_HAS_NO_TIME)?;
    let tracks = commands.captures().lanes().ok().ok_or(GONE)?;
    let source = source_of(tracks.get(LaneTrack::of(track)).ok_or(GONE)?)?;
    let number = if field.kind == FieldKind::Samples {
        // a series of one channel names none
        NumberPickOwned::Channel(Index::new(path.parse().unwrap_or(0)))
    } else {
        field_number(path).ok_or(LONG_NAME)?
    };
    Ok((source, number))
}

fn track_of(field: &DraggedField) -> Option<(TrackId, &str)> {
    match &field.field {
        FieldRefOwned::Track { track, path } => Some((*track, path.as_str())),
        _ => None,
    }
}
