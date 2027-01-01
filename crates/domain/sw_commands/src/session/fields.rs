//! `session.fields`: fields of tracks put into lanes and on axes of XY views (TL-383).

use super::{Reply, edit_in, looks};
use crate::commands::Commands;
use crate::edits::Args;
use crate::process::Process;
use crate::project;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{EntryRef, FieldRefOwned, LookupError, SeriesChannel, SourceRefOwned, TrackId, TrackPair, TrackRef};
use sw_capture::eventfull_store::{LaneTrack, Store, TrackFacts, TrackShape};
use sw_items::field_view::{BoundChannel, FieldLaneOwned, FieldOnAxisOwned, TrackFieldOwned};
use sw_lane_split::{Field, Fields};
use sw_poses_api::NumberPickOwned;
use sw_session_api::{
    FIELD_AXES_MAX, FIELD_LANES_MAX, FIELDS_OVER_MAX, FieldAxisInfoOwned, FieldLaneInfoOwned, FieldPlaceOwned, FieldShows, FieldViewsOwned,
    SessionError, TRACK_FIELDS_MAX, TrackFieldInfoOwned, XyAxis,
};
use sw_session_host::calls::{cut, invalid, too_many};
use sw_track_reads::source_in_file;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

const _: () = assert!(
    FIELDS_OVER_MAX == sw_items::field_view::LANE_FIELDS_MAX,
    "a project keeps every field a command draws in a lane"
);
const _: () = assert!(
    sw_api_types::TRACK_FIELD_PATH_MAX == sw_items::field_view::FIELD_VIEW_PATH_MAX,
    "a project keeps every path a command takes"
);

/// The `fields` level of `session`, as [Commands] serves it.
pub struct FieldsLevel<'a> {
    process: &'a Arc<Process>,
}

/// A field of a track, found in the session.
struct Found {
    stored: TrackFieldOwned,
    field: Field,
}

fn refused<T>(error: SessionError) -> Reply<T> {
    Err(CallError::Api(error))
}

/// The start of `text` that fits a field of `MAX` bytes.
fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(cut(text, MAX).to_owned()).expect("cut to its most")
}

fn unknown_track() -> SessionError {
    SessionError::Lookup { lookup: LookupError::UnknownTrack }
}

/// The fields of `track` of `session`; refused for a track of samples and one on a clock of its own.
pub(crate) fn fields_of(process: &Process, session: &Session, track: TrackId) -> Reply<Fields> {
    let captures = session.tapes().captures().clone();
    let tracks = captures.lanes().map_err(|e| project::io("read", &e))?;
    let Some(facts) = tracks.get(LaneTrack::of(track)) else {
        return refused(unknown_track());
    };
    if facts.clock != captures.clock().key() {
        return refused(SessionError::FieldOtherClock);
    }
    items_of((process, session), captures.store(), facts)
}

/// The fields of the items of the track that `facts` tells of; refused for a track of samples.
fn items_of((process, session): (&Process, &Session), store: &Store, facts: &TrackFacts) -> Reply<Fields> {
    let decoders = looks::lane_decoders(process, session);
    let fields = Fields::of(store, &decoders, facts).map_err(|e| project::io("read", &e))?;
    fields.ok_or(CallError::Api(SessionError::SamplesHaveLane))
}

/// The fields of a track, for a widget that names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackFields {
    /// Those of its items.
    Items(Vec<TrackFieldInfoOwned>),
    /// It holds samples of this many channels: an axis takes each.
    Samples(u16),
    /// It has none that a view shows: it does not read, or counts another clock.
    None,
}

/// `fields` as the command API tells them.
fn infos(fields: &Fields) -> Vec<TrackFieldInfoOwned> {
    let told = fields.list.iter().take(TRACK_FIELDS_MAX).map(|field| TrackFieldInfoOwned {
        path: short(&field.path),
        unit: short(&field.unit),
        shows: if field.is_number() { FieldShows::Number } else { FieldShows::Words },
    });
    told.collect()
}

impl Commands {
    /// The fields of `track` of the session shown that a view can show (TL-383).
    pub fn track_fields(&self, track: TrackId) -> TrackFields {
        let session = self.shown();
        match channels(&session, track) {
            Ok(Some(channels)) => TrackFields::Samples(channels),
            Ok(None) => fields_of(&self.process, &session, track).map_or(TrackFields::None, |fields| TrackFields::Items(infos(&fields))),
            Err(_) => TrackFields::None,
        }
    }

    /// The fields of `track` of the session shown on whatever clock it counts, for one that reads the track itself. A lane or
    /// an axis takes those of [Self::track_fields] alone.
    pub fn held_fields(&self, track: TrackId) -> TrackFields {
        let session = self.shown();
        let captures = session.tapes().captures().clone();
        let Ok(tracks) = captures.lanes() else {
            return TrackFields::None;
        };
        let Some(facts) = tracks.get(LaneTrack::of(track)) else {
            return TrackFields::None;
        };
        if let TrackShape::Series { channels } = facts.kind {
            return TrackFields::Samples(channels);
        }
        let fields = items_of((&self.process, &session), captures.store(), facts);
        fields.map_or(TrackFields::None, |fields| TrackFields::Items(infos(&fields)))
    }

    /// The unit of the samples of `track`, a series of the session shown; empty where it tells none.
    pub fn samples_unit(&self, track: TrackId) -> String {
        let captures = self.shown().tapes().captures().clone();
        let tracks = captures.lanes().ok();
        let facts = tracks.as_ref().and_then(|tracks| tracks.get(LaneTrack::of(track)));
        facts.map(|facts| unit_of_samples(captures.store(), facts)).unwrap_or_default()
    }

    /// The track that the project shown records the item at `path` of the device under `role` on, and what its lane is
    /// called; `None` where it does not. Of several, as after an update of the device, the one still written.
    pub fn recorded_from(&self, role: &str, path: &str) -> Option<(TrackId, String)> {
        let tracks = self.shown().tapes().captures().lanes().ok()?;
        let own = tracks.facts().filter(|facts| is_recorded_from(facts, role, path));
        own.max_by_key(|facts| facts.live).map(|facts| (facts.id, facts.display.clone()))
    }

    /// All tracks that the project shown records the item at `path` of the device under `role` on, each in its newest run: one
    /// for each take of a device, the one of [Self::recorded_from] first.
    pub fn recordings_of(&self, role: &str, path: &str) -> Vec<TrackRef> {
        let Ok(tracks) = self.shown().tapes().captures().lanes() else {
            return Vec::new();
        };
        let mut own: Vec<_> = tracks.facts().filter(|facts| is_recorded_from(facts, role, path)).collect();
        own.sort_by_key(|facts| facts.live);
        own.iter().rev().map(|facts| TrackRef { run: facts.run, track: facts.id }).collect()
    }
}

/// Whether a track of the project itself holds the item at `path` of the device under `role`, or of the file that stands for one.
fn is_recorded_from(facts: &TrackFacts, role: &str, path: &str) -> bool {
    if facts.project.is_some() || facts.label != path {
        return false;
    }
    let dimension = |name: &str| facts.dimensions.iter().find(|(own, _)| own == name).map(|(_, value)| value.as_str());
    match dimension(sw_capture::DEVICE_DIMENSION) {
        Some(device) => device == role,
        None => source_in_file(dimension, path).is_some_and(|source| source.role.0.as_str() == role),
    }
}

/// The unit that `number` of `source` counts in, as its track in `session` tells it, the one still written of several; empty where
/// it tells none, and where the project has no such track.
pub(crate) fn unit_of_number((process, session): (&Process, &Session), source: &SourceRefOwned, number: &NumberPickOwned) -> String {
    let captures = session.tapes().captures().clone();
    let Ok(tracks) = captures.lanes() else {
        return String::new();
    };
    let own = tracks.facts().filter(|facts| is_recorded_from(facts, source.role.0.as_str(), source.path.as_str()));
    let Some(facts) = own.max_by_key(|facts| facts.live) else {
        return String::new();
    };
    let path = match number {
        NumberPickOwned::Whole => "",
        NumberPickOwned::Field(path) => path.as_str(),
        NumberPickOwned::Channel(_) => return unit_of_samples(captures.store(), facts),
        NumberPickOwned::Unknown(_) => return String::new(),
    };
    let fields = items_of((process, session), captures.store(), facts).ok();
    fields.and_then(|fields| fields.get(path).map(|field| field.unit.clone())).unwrap_or_default()
}

/// The unit of the samples of the track of `facts`; empty where it tells none.
fn unit_of_samples(store: &Store, facts: &TrackFacts) -> String {
    let described = store.described(facts.run).ok();
    let def = described.as_ref().and_then(|described| described.track_by_id(facts.id));
    def.map(sw_reader::unit_of).unwrap_or_default()
}

/// The number of channels of the series `track` on the clock of `session`; `None` for a track of another shape.
fn channels(session: &Session, track: TrackId) -> Reply<Option<u16>> {
    let captures = session.tapes().captures().clone();
    let tracks = captures.lanes().map_err(|e| project::io("read", &e))?;
    Ok(match tracks.get(LaneTrack::of(track)) {
        Some(facts) if facts.clock == captures.clock().key() => match facts.kind {
            TrackShape::Series { channels } => Some(channels),
            _ => None,
        },
        _ => None,
    })
}

/// `field` as the project stores it.
fn told(field: &TrackFieldOwned) -> FieldRefOwned {
    FieldRefOwned::Track { track: field.track, path: short(field.path.as_str()) }
}

fn bound(channel: SeriesChannel) -> BoundChannel {
    BoundChannel { run: channel.run, track: channel.track, channel: channel.channel }
}

fn channel(bound: BoundChannel) -> SeriesChannel {
    SeriesChannel { run: bound.run, track: bound.track, channel: bound.channel }
}

/// Whether `axis` is the one up.
fn is_up(axis: XyAxis) -> Reply<bool> {
    match axis {
        XyAxis::X => Ok(false),
        XyAxis::Y => Ok(true),
        XyAxis::Unknown(_) => Err(invalid(2, "the axis is one of a newer version")),
    }
}

/// A lane of `fields`; refused for more than [FIELDS_OVER_MAX].
fn lane_of(fields: Vec<TrackFieldOwned>) -> Reply<FieldLaneOwned> {
    if fields.len() > FIELDS_OVER_MAX {
        return Err(too_many(FIELDS_OVER_MAX));
    }
    Ok(FieldLaneOwned {
        fields: MaxLen::new(fields).expect("no more than FIELDS_OVER_MAX"),
    })
}

impl<'a> FieldsLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// Finds `field` in `session`.
    fn find(&self, session: &Session, field: FieldRefOwned) -> Reply<Found> {
        let (track, path) = match field {
            FieldRefOwned::Track { track, path } => (track, path),
            FieldRefOwned::Column { .. } => return refused(SessionError::ColumnHasNoTime),
            FieldRefOwned::Unknown(_) => return Err(invalid(1, "the field is of a source of a newer version")),
        };
        let fields = fields_of(self.process, session, track)?;
        let Some(field) = fields.get(path.as_str()) else {
            return refused(SessionError::UnknownField);
        };
        Ok(Found {
            stored: TrackFieldOwned { track, path: short(path.as_str()) },
            field: field.clone(),
        })
    }

    /// `field` as an axis takes it: a number of the items of a track, or a channel of a series.
    fn for_axis(&self, session: &Session, field: FieldRefOwned) -> Reply<TrackFieldOwned> {
        if let FieldRefOwned::Track { track, path } = &field
            && let Some(channels) = channels(session, *track)?
        {
            let channel = if path.is_empty() {
                Some(0)
            } else {
                path.as_str().parse::<u16>().ok()
            };
            return if channel.is_some_and(|channel| channel < channels) {
                Ok(TrackFieldOwned { track: *track, path: short(path.as_str()) })
            } else {
                refused(SessionError::UnknownField)
            };
        }
        let found = self.find(session, field)?;
        if found.field.is_number() {
            Ok(found.stored)
        } else {
            refused(SessionError::FieldNotNumber)
        }
    }

    /// Finds the first field that a lane of `fields` draws, and refuses `over` where it does not go over it.
    fn goes_over(&self, session: &Session, under: &TrackFieldOwned, over: &Found) -> Reply<()> {
        let under = self.find(session, told(under))?;
        if !under.field.is_number() || !over.field.is_number() {
            return refused(SessionError::FieldNotNumber);
        }
        if under.field.unit != over.field.unit {
            return refused(SessionError::OtherUnit);
        }
        Ok(())
    }

    /// Adds a lane of `fields` to `session` and tells its number.
    fn add(&self, cx: &CallContext, session: &Session, fields: Vec<TrackFieldOwned>) -> Reply<EntryRef> {
        if sw_session::fields_shown(session.tapes().captures()).lanes.len() >= FIELD_LANES_MAX {
            return Err(too_many(FIELD_LANES_MAX));
        }
        let lane = lane_of(fields)?;
        let made: EntryRef = edit_in(session, cx, Args::FIRST, |tapes, by| tapes.add_field_lane(by, &lane))?;
        self.process.looks.moved();
        Ok(made.item_id(0).ok_or_else(|| Error::internal("the entry holds no item"))?)
    }

    /// Draws the field `found` over those of the lane `id` of `session`, and tells the lane's number. One that is there
    /// already changes nothing.
    fn put_over(&self, cx: &CallContext, session: &Session, id: EntryRef, found: Found) -> Reply<EntryRef> {
        let lanes = sw_session::fields_shown(session.tapes().captures()).lanes;
        let Some((_, lane)) = lanes.into_iter().find(|(own, _)| *own == id) else {
            return refused(SessionError::Lookup { lookup: LookupError::UnknownEntry });
        };
        let mut fields = lane.fields.into_inner();
        if fields.contains(&found.stored) {
            return Ok(id);
        }
        if let Some(under) = fields.first() {
            self.goes_over(session, under, &found)?;
        }
        fields.push(found.stored);
        let lane = lane_of(fields)?;
        let _entry: EntryRef = edit_in(session, cx, Args::FIRST, |tapes, by| tapes.change_field_lane(by, id, &lane))?;
        self.process.looks.moved();
        Ok(id)
    }
}

impl sw_session_api::fields::Fields for FieldsLevel<'_> {
    async fn of_track(&self, cx: &CallContext, track: TrackId) -> Reply<MaxLen<Vec<TrackFieldInfoOwned>, TRACK_FIELDS_MAX>> {
        let session = self.process.session(cx)?;
        let fields = fields_of(self.process, &session, track)?;
        Ok(MaxLen::new(infos(&fields)).expect("taken to TRACK_FIELDS_MAX"))
    }

    async fn list(&self, cx: &CallContext) -> Reply<FieldViewsOwned> {
        let session = self.process.session(cx)?;
        let shown = sw_session::fields_shown(session.tapes().captures());
        let lanes = shown.lanes.iter().take(FIELD_LANES_MAX).map(|(lane, own)| FieldLaneInfoOwned {
            lane: *lane,
            fields: MaxLen::new(own.fields.iter().map(told).collect()).expect("as many as the project keeps"),
        });
        let axes = shown.axes.iter().take(FIELD_AXES_MAX).map(|on| FieldAxisInfoOwned {
            view: TrackPair { x: channel(on.x), y: channel(on.y) },
            axis: if on.is_up { XyAxis::Y } else { XyAxis::X },
            field: told(&on.field),
        });
        Ok(FieldViewsOwned {
            lanes: MaxLen::new(lanes.collect()).expect("taken to FIELD_LANES_MAX"),
            axes: MaxLen::new(axes.collect()).expect("taken to FIELD_AXES_MAX"),
        })
    }

    async fn show(&self, cx: &CallContext, field: FieldRefOwned, place: FieldPlaceOwned) -> Reply<EntryRef> {
        let session = self.process.session(cx)?;
        let found = self.find(&session, field)?;
        match place {
            FieldPlaceOwned::NewLane => self.add(cx, &session, vec![found.stored]),
            FieldPlaceOwned::With(under) => {
                let under = self.find(&session, under)?.stored;
                self.goes_over(&session, &under, &found)?;
                let mut fields = vec![under, found.stored];
                fields.dedup();
                self.add(cx, &session, fields)
            }
            FieldPlaceOwned::Over(id) => self.put_over(cx, &session, id, found),
            FieldPlaceOwned::Unknown(_) => Err(invalid(2, "the place is one of a newer version")),
        }
    }

    async fn remove_lane(&self, cx: &CallContext, lane: EntryRef) -> Reply<()> {
        let session = self.process.session(cx)?;
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.remove_field_lane(by, lane))?;
        self.process.looks.moved();
        Ok(())
    }

    async fn put_on_axis(&self, cx: &CallContext, view: TrackPair, axis: XyAxis, field: FieldRefOwned) -> Reply<()> {
        let session = self.process.session(cx)?;
        let field = self.for_axis(&session, field)?;
        let on = FieldOnAxisOwned { x: bound(view.x), y: bound(view.y), is_up: is_up(axis)?, field };
        let axes = sw_session::fields_shown(session.tapes().captures()).axes;
        if axes.contains(&on) {
            return Ok(());
        }
        let is_new = axes.iter().all(|had| (had.x, had.y, had.is_up) != (on.x, on.y, on.is_up));
        if is_new && axes.len() >= FIELD_AXES_MAX {
            return Err(too_many(FIELD_AXES_MAX));
        }
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.put_on_axis(by, &on))?;
        self.process.looks.moved();
        Ok(())
    }

    async fn clear_axis(&self, cx: &CallContext, view: TrackPair, axis: XyAxis) -> Reply<()> {
        let session = self.process.session(cx)?;
        let of = (bound(view.x), bound(view.y), is_up(axis)?);
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.clear_axis(by, of))?;
        self.process.looks.moved();
        Ok(())
    }
}
