//! Tracks a caller makes and fills (SCR-1): a run of its own per call, its items told by the caller in order of time.
//! The run is listed on its tape by an entry of the caller, so an undo takes it back: [Tapes::resync] then sets the
//! run aside, closed and hidden, and a redo takes it out again.

use crate::tape_error::{AddedFull, TapeError};
use sw_api_types::{ActorId, EntryRef, SessionTime, TapeRun, TrackId};
use sw_capture::eventfull_store::{EventsWriter, StoreError};
use sw_capture::{Capture, CaptureError, EventsTrack, Tick, TrackHints, TrackShape};
use sw_items::script::SCRIPT_ITEM_PATH;
use sw_items::{ITEMS_VERSION, WIRE};
use ww_si::Count;
use ww_si::units::{Byte, Item};

/// Bytes an item takes beside its payload, at most: its start, its end and its length.
pub(crate) const ITEM_HEAD_BYTES: u64 = 24;
/// The dimension that tells the tracks of one call apart: their place in it.
const INDEX_DIMENSION: &str = "index";
/// The dimension that tells how the items of a track lie in time, for a project opened again.
const KIND_DIMENSION: &str = "kind";
/// The dimension that tells the tracks of two calls apart: the nonce of their run.
const MADE_DIMENSION: &str = "made";

/// The shapes of made tracks, by the name their definition keeps.
const KINDS: [(&str, TrackShape); 4] = [
    ("points", TrackShape::Points),
    ("spans", TrackShape::Spans),
    ("series", TrackShape::Series),
    ("state", TrackShape::State),
];

/// The shape of a made track by the dimensions its run defines it with, of which `dimension` tells the value by name;
/// `None` for a track no caller made. It holds after the run closed and the project was opened again.
pub fn made_shape<'d>(dimension: impl Fn(&str) -> Option<&'d str>) -> Option<TrackShape> {
    dimension(MADE_DIMENSION)?;
    let kind = dimension(KIND_DIMENSION)?;
    KINDS.iter().find(|(name, _)| *name == kind).map(|(_, shape)| *shape)
}

/// The name a definition keeps for `shape`.
fn kind_name(shape: TrackShape) -> &'static str {
    match shape {
        TrackShape::Points => "points",
        TrackShape::Spans => "spans",
        TrackShape::Series => "series",
        TrackShape::State => "state",
    }
}

/// Items could not be appended to a track, or its run not finished.
#[derive(Debug)]
pub enum MadeError {
    /// No caller made the track, or its run ended.
    NotMade,
    /// Another actor made the track.
    NotOwner,
    /// An item starts before the one it follows.
    OutOfOrder,
    /// An item has an end on a track that holds no spans.
    NoSpans,
    /// An item ends before it starts.
    Backward,
    /// Scripts and agents added what they may to the session.
    Full(AddedFull),
    /// The store refused an item.
    Store {
        /// How many items of the call it took before.
        kept: usize,
        /// Why it refused the next one.
        error: StoreError,
    },
    /// The run did not close.
    Tape(TapeError),
}

impl core::fmt::Display for MadeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let text = match self {
            MadeError::Store { kept, .. } => {
                return write!(f, "the store refused an item; the {kept} of the call before it are kept");
            }
            MadeError::Full(full) => return write!(f, "{full}"),
            MadeError::NotMade => "no caller made the track, or its run ended",
            MadeError::NotOwner => "another actor made the track",
            MadeError::OutOfOrder => "an item starts before the one it follows",
            MadeError::NoSpans => "only an item on a track of spans has an end",
            MadeError::Backward => "an item ends before it starts",
            MadeError::Tape(_) => "the run did not close",
        };
        f.write_str(text)
    }
}

impl core::error::Error for MadeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            MadeError::Store { error, .. } => Some(error),
            MadeError::Tape(error) => Some(error),
            // its text is this error's already
            MadeError::Full(_) => None,
            MadeError::NotMade | MadeError::NotOwner | MadeError::OutOfOrder | MadeError::NoSpans | MadeError::Backward => None,
        }
    }
}

/// A track to make.
#[derive(Clone, Debug)]
pub struct NewMade {
    /// Its name.
    pub name: String,
    /// How its items lie in time.
    pub shape: TrackShape,
    /// The unit of its values as text; empty for texts and plain numbers.
    pub unit: String,
}

/// An item to append: when it lies, and the bytes of its `sw_items::script::ScriptItem`.
#[derive(Clone, Debug)]
pub struct MadePayload {
    /// When it starts.
    pub start: SessionTime,
    /// When it ends, on a track of spans.
    pub end: Option<SessionTime>,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

impl MadePayload {
    /// The most bytes `items` take in a store.
    pub fn size(items: &[Self]) -> Count<Byte, u64> {
        let sizes = items.iter().map(|item| (item.bytes.len() as u64).saturating_add(ITEM_HEAD_BYTES));
        Count::new(sizes.fold(0, u64::saturating_add))
    }
}

/// The run of the tracks one call made, and the entry that lists it.
#[derive(Clone, Debug)]
pub struct MadeRun {
    /// The tape and the run.
    pub at: TapeRun,
    /// The tracks, in the order asked for.
    pub tracks: Vec<TrackId>,
    /// The entry of the project track, which an undo takes back.
    pub entry: EntryRef,
}

/// A track a caller made.
pub struct MadeTrack {
    track: TrackId,
    name: String,
    shape: TrackShape,
    unit: String,
    /// When its last item starts.
    last: Option<SessionTime>,
    items: Count<Item, u64>,
    /// Its writer; none once the run is closed.
    writer: Option<EventsWriter>,
}

impl core::fmt::Debug for MadeTrack {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("MadeTrack")
            .field("track", &self.track)
            .field("name", &self.name)
            .field("shape", &self.shape)
            .field("unit", &self.unit)
            .field("items", &self.items)
            .finish_non_exhaustive()
    }
}

impl MadeTrack {
    /// Its id in its run.
    pub fn id(&self) -> TrackId {
        self.track
    }

    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// How its items lie in time.
    pub fn shape(&self) -> TrackShape {
        self.shape
    }

    /// The unit of its values as text.
    pub fn unit(&self) -> &str {
        &self.unit
    }

    /// Whether every item of `items` fits after the last one.
    pub(crate) fn check(&self, items: &[MadePayload]) -> Result<(), MadeError> {
        let mut last = self.last;
        for item in items {
            if last.is_some_and(|last| item.start.raw() < last.raw()) {
                return Err(MadeError::OutOfOrder);
            }
            if let Some(end) = item.end {
                if self.shape != TrackShape::Spans {
                    return Err(MadeError::NoSpans);
                }
                if end.raw() < item.start.raw() {
                    return Err(MadeError::Backward);
                }
            }
            last = Some(item.start);
        }
        Ok(())
    }

    /// Writes `items`, which [Self::check] took: those before it when the store refuses one. How many the track holds
    /// then.
    pub(crate) fn append(&mut self, items: &[MadePayload]) -> Result<Count<Item, u64>, MadeError> {
        let writer = self.writer.as_mut().ok_or(MadeError::NotMade)?;
        for (kept, item) in items.iter().enumerate() {
            let end = item.end.unwrap_or(item.start);
            let pushed = writer.push(Tick(item.start.raw()), Tick(end.raw()), 0, &item.bytes);
            pushed.map_err(|error| MadeError::Store { kept, error })?;
            self.last = Some(item.start);
            self.items = self.items.saturating_add(Count::new(1));
        }
        Ok(self.items)
    }
}

/// The tracks of one call, on a run of their own.
#[derive(Debug)]
pub struct MadeTracks {
    /// The actor that made them, the only one that fills them.
    pub(crate) owner: ActorId,
    pub(crate) tracks: Vec<MadeTrack>,
}

impl MadeTracks {
    /// Adds `tracks` of `owner` to the run `capture` writes.
    pub(crate) fn add(capture: &mut Capture, owner: ActorId, tracks: &[NewMade]) -> Result<Self, CaptureError> {
        let nonce = format!("{:016x}", capture.id().nonce);
        let mut made = Vec::with_capacity(tracks.len());
        for (index, new) in tracks.iter().enumerate() {
            let index = index.to_string();
            let shape = EventsTrack {
                label: &new.name,
                dimensions: &[
                    (INDEX_DIMENSION, index.as_str()),
                    (KIND_DIMENSION, kind_name(new.shape)),
                    (MADE_DIMENSION, nonce.as_str()),
                ],
                item_crate: ITEMS_VERSION,
                item_path: SCRIPT_ITEM_PATH,
                item_wire: WIRE,
                spans: new.shape == TrackShape::Spans,
            };
            let (track, writer) = capture.add_events(&shape, TrackHints::default())?;
            made.push(MadeTrack {
                track,
                name: new.name.clone(),
                shape: new.shape,
                unit: new.unit.clone(),
                last: None,
                items: Count::new(0),
                writer: Some(writer),
            });
        }
        Ok(Self { owner, tracks: made })
    }

    /// The tracks, in the order they were asked for.
    pub fn tracks(&self) -> &[MadeTrack] {
        &self.tracks
    }

    /// Lets go of the tracks' writers, so that the run can close; the tracks stay listed.
    pub(crate) fn close(&mut self) {
        for track in &mut self.tracks {
            track.writer = None;
        }
    }

    /// Seals each track's open chunk, so that its items are in the store's files while the run goes on.
    pub(crate) fn seal(&mut self) -> Result<(), StoreError> {
        self.tracks.iter_mut().filter_map(|track| track.writer.as_mut()).try_for_each(EventsWriter::seal)
    }

    /// When the last item of any track starts.
    pub(crate) fn last(&self) -> Option<SessionTime> {
        self.tracks.iter().filter_map(|track| track.last).max_by_key(|at| at.raw())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_reads_back_from_the_dimensions_of_its_track() {
        for shape in [TrackShape::Points, TrackShape::Spans, TrackShape::Series, TrackShape::State] {
            let told = |name: &str| match name {
                MADE_DIMENSION => Some("00"),
                KIND_DIMENSION => Some(kind_name(shape)),
                _ => None,
            };
            assert_eq!(made_shape(told), Some(shape), "{shape:?}");
        }
        let other = |name: &str| (name == KIND_DIMENSION).then_some("series");
        assert_eq!(made_shape(other), None, "a track no caller made");
    }
}
