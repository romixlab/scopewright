//! How a track says an orientation, and how its thing stands at a time (TL-385).
//!
//! [Convention::of] finds what the numbers of a track mean, as its lane does. [Convention::at] reads the numbers in effect at a time
//! and gives the turn they say. Where there are none it says why, and never gives an older turn.
//!
//! [find] ranks the conventions by what an accelerometer and a gyroscope measured beside the numbers, and [Convention::mounting] says
//! how the sensor sits on its thing by three motions (TL-386). Neither keeps anything.

mod candidates;
mod find;
mod fit;
mod mounting;
mod sensors;
mod told;

pub use find::{Found, MOMENTS, NoSearch, Search, Sensor, find, may_find};
pub use fit::{Degrees, Doubt, ERROR_MAX, Fit, LEAD_MIN, MOMENTS_MIN, Ranking, TILT_MIN, TILTED_MIN};
pub use mounting::{ASTRAY_MAX, MOTION_MIN, Motion, MotionFault, Motions, Mounted, NoMounting, RIGHT_ANGLES_MAX, mounting_of};
pub use told::{kept, told};

use core::fmt;
use eventfull_orientation::{
    Fault, FormOwned, OrientationOwned, PartAtOwned, Pose, SourceOwned, TrackOrientationsOwned, path_of, recognise,
};
use eventfull_view::decode::Decoders;
use eventfull_view::icons::{IconTrack, OrientationPart, orientation_parts};
use eventfull_view::series::radians_per;
use sw_api_types::eventfull_core::PathEditOwned;
use sw_api_types::{SessionTime, TrackId};
use sw_capture::eventfull_store::{LaneTrack, Store, StoreError, TrackFacts, TrackShape, Tracks};
use sw_capture::{Actor, Captures};
use sw_track_reads::{HeldNumber, NoNumbers, NumberPick, NumbersAt, Reply, TrackHost, TrackNumbersWanted, numbers_of_tracks};
use ww_si::units::Item;
use ww_si::{Count, Index};

/// The kind of the view that shows the model of a track large (TL-385).
pub const ORIENTATION_VIEW: &str = "orientation";

/// What the numbers of a track mean as an orientation.
#[derive(Debug, Clone, PartialEq)]
pub struct Convention {
    /// The first orientation the track says, the one its lane draws.
    of: OrientationOwned,
    /// The name of its model on a lane.
    model: String,
    /// Whether the project keeps it; else the names of the numbers say it.
    is_kept: bool,
    /// How many more orientations the project keeps for the track.
    others: Count<Item, u32>,
    /// Where each number is read.
    wanted: Vec<TrackNumbersWanted>,
    /// The radians in one of each number where its item tells no unit.
    radians: Vec<f64>,
}

/// Why the numbers of a track mean no orientation.
#[derive(Debug)]
pub enum NoConvention {
    /// The project has no such track.
    NoTrack,
    /// Nobody said that its numbers are an orientation, and their names do not.
    NotSaid,
    /// What the project keeps of it cannot be used.
    Unusable(String),
    /// The project does not read.
    Store(StoreError),
}

impl fmt::Display for NoConvention {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTrack => f.write_str("the project has no such track"),
            Self::NotSaid => f.write_str("its numbers say no orientation: choose Orientation in the menu of its lane"),
            Self::Unusable(why) => write!(f, "how it says an orientation cannot be used: {why}"),
            Self::Store(why) => write!(f, "the project does not read: {why}"),
        }
    }
}

impl std::error::Error for NoConvention {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(why) => Some(why),
            Self::NoTrack | Self::NotSaid | Self::Unusable(_) => None,
        }
    }
}

impl From<StoreError> for NoConvention {
    fn from(why: StoreError) -> Self {
        Self::Store(why)
    }
}

/// Keeps with the project of `store` that the numbers of `track` say the orientation `of`, by one entry of `by`, as the menu of its
/// lane does.
///
/// # Errors
///
/// [NoConvention::Unusable] for an orientation that no project keeps, else what the store says.
pub fn keep(store: &Store, by: Actor, track: TrackId, of: OrientationOwned) -> Result<(), NoConvention> {
    let now = store.path_value(&path_of(track));
    let edit = TrackOrientationsOwned::one(of).put(track, now.as_ref());
    let edit = edit.map_err(|why| NoConvention::Unusable(why.to_string()))?;
    store.edit_paths_as(by, vec![edit])?;
    Ok(())
}

/// The edit that has the numbers of `track` say the orientation `of` in the project of `captures`, in place of what they said.
/// `decoders` are those of its lane.
///
/// # Errors
///
/// [NoConvention] for a track that is not there, and for an orientation that no project keeps or whose numbers are not there.
pub fn putting(captures: &Captures, decoders: &Decoders, (track, of): (TrackId, OrientationOwned)) -> Result<PathEditOwned, NoConvention> {
    let tracks = captures.lanes()?;
    let facts = tracks.get(LaneTrack::of(track)).ok_or(NoConvention::NoTrack)?;
    let store = captures.store();
    let mut parts = parts_of(store, facts, decoders)?.1;
    parts.extend(parts_of_others(store, &tracks, (&of, decoders))?);
    let keeps = TrackOrientationsOwned::one(of);
    check(&keeps, &tracks, facts)?;
    let sources = keeps.orientations.iter().flat_map(|of| of.form.sources());
    let missing = sources.into_iter().find(|source| !parts.iter().any(|part| part.part.source == **source));
    if let Some(missing) = missing {
        return Err(NoConvention::Unusable(no_number(missing)));
    }
    let edit = keeps.put(track, store.path_value(&path_of(track)).as_ref());
    edit.map_err(|why| NoConvention::Unusable(why.to_string()))
}

/// What is said of `source`, a number that its track does not have.
fn no_number(source: &SourceOwned) -> String {
    match &source.at {
        PartAtOwned::Channel(channel) => format!("the track has no channel {channel}"),
        PartAtOwned::Field(path) => format!("the items have no number {path}"),
        PartAtOwned::Unknown(_) => "a number of it is from a later version".to_owned(),
    }
}

/// The edit that takes away what the project of `store` keeps of how `track` says an orientation; `None` where it keeps nothing.
///
/// # Errors
///
/// [NoConvention::Unusable] where a later version made it.
pub fn clearing(store: &Store, track: TrackId) -> Result<Option<PathEditOwned>, NoConvention> {
    let edit = TrackOrientationsOwned::remove(track, store.path_value(&path_of(track)).as_ref());
    edit.map_err(|why| NoConvention::Unusable(why.to_string()))
}

/// The quaternion whose parts w, x, y and z are the channels of a series in this order, body to world, Z up.
#[must_use]
pub fn wxyz() -> OrientationOwned {
    let [w, x, y, z] = [0, 1, 2, 3].map(SourceOwned::channel);
    OrientationOwned::of(FormOwned::Quaternion { w, x, y, z })
}

/// What a track says of its thing at a time.
#[derive(Debug, Clone, PartialEq)]
pub enum TurnAt {
    /// The thing stands so.
    Held(Stands),
    /// Its numbers are in effect and say no orientation.
    NoTurn {
        /// Why they say none.
        fault: Fault,
        /// The numbers, in the order of the convention; not a number where an item holds none.
        numbers: Vec<f64>,
    },
    /// No number is in effect.
    Missing(NoNumbers),
}

/// How a thing stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Stands {
    /// Its turn, and what is wrong with numbers that are only near one.
    pub pose: Pose,
    /// The numbers, in the order of the convention.
    pub numbers: Vec<f64>,
    /// Since when they are in effect: the oldest of them.
    pub since: SessionTime,
    /// When the first of the next ones was due; `None` for a track without a pace.
    pub due: Option<SessionTime>,
}

impl Stands {
    /// Whether the next numbers were due before `at`, so that these may be old.
    #[must_use]
    pub fn is_late(&self, at: SessionTime) -> bool {
        self.due.is_some_and(|due| at > due)
    }
}

impl Convention {
    /// What the numbers of `track` mean: what the project of `captures` keeps of it, else what their names say. `decoders` are
    /// those of its lane.
    ///
    /// # Errors
    ///
    /// [NoConvention] where they mean no orientation.
    pub fn of(captures: &Captures, decoders: &Decoders, track: TrackId) -> Result<Self, NoConvention> {
        let tracks = captures.lanes()?;
        let facts = tracks.get(LaneTrack::of(track)).ok_or(NoConvention::NoTrack)?;
        let store = captures.store();
        let (icons, mut parts) = parts_of(store, facts, decoders)?;
        let kept = kept_of(store, &tracks, facts)?;
        let is_kept = kept.is_some();
        let count = kept.as_ref().map_or(0, |kept| kept.orientations.len());
        let others = Count::new(u32::try_from(count.saturating_sub(1)).unwrap_or(u32::MAX));
        let of = match kept {
            Some(kept) => kept.orientations.into_iter().next(),
            // another picture was made for such a track
            None if decoders.has_icons(&icons) => None,
            None => named_by(&parts),
        };
        let of = of.ok_or(NoConvention::NotSaid)?;
        parts.extend(parts_of_others(store, &tracks, (&of, decoders))?);
        let radians = |source: &SourceOwned| parts.iter().find(|part| part.part.source == *source)?.radians;
        let sources = of.form.sources();
        Ok(Self {
            model: model_name(&facts.label, &of),
            is_kept,
            others,
            wanted: sources.iter().map(|source| wanted(source, track)).collect(),
            radians: sources.iter().map(|source| radians(source).unwrap_or(1.0)).collect(),
            of,
        })
    }

    /// The orientation itself.
    #[must_use]
    pub const fn orientation(&self) -> &OrientationOwned {
        &self.of
    }

    /// How many more orientations the project keeps for the track: its views show the first.
    #[must_use]
    pub const fn others(&self) -> Count<Item, u32> {
        self.others
    }

    /// The convention in words: `wxyz, body to world, Z up`.
    #[must_use]
    pub fn words(&self) -> String {
        self.of.words()
    }

    /// The names of the numbers, in their order.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        let letters: &[&str] = match &self.of.form {
            FormOwned::Quaternion { .. } => &["w", "x", "y", "z"],
            FormOwned::Angles { .. } => &["1st angle", "2nd angle", "3rd angle"],
            _ => &[],
        };
        let of_matrix = |nth: usize| format!("row {}, column {}", nth / 3 + 1, nth % 3 + 1);
        let name = |nth: usize| letters.get(nth).map_or_else(|| of_matrix(nth), |letter| (*letter).to_owned());
        (0..self.wanted.len()).map(name).collect()
    }

    /// The name that lanes draw the model of the track by.
    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    /// Whether the project keeps it; else the names of the numbers say it by themselves.
    #[must_use]
    pub const fn is_kept(&self) -> bool {
        self.is_kept
    }

    /// How the thing stands `at` a time of `session`.
    ///
    /// # Errors
    ///
    /// When the project does not read. A track that does not read says so as what is missing.
    pub fn at(&self, session: &impl TrackHost, at: SessionTime) -> Reply<TurnAt> {
        Ok(self.turn_of(&numbers_of_tracks(session, at, &self.wanted)?))
    }

    /// The turn that `said`, one answer for each number, makes.
    fn turn_of(&self, said: &[NumbersAt]) -> TurnAt {
        let mut numbers = Vec::with_capacity(said.len());
        let (mut since, mut due): (Option<SessionTime>, Option<SessionTime>) = (None, None);
        for (nth, said) in said.iter().enumerate() {
            let held = match said {
                NumbersAt::Held(held) => held,
                NumbersAt::Missing(why) => return TurnAt::Missing(*why),
            };
            numbers.push((held.numbers.first().and_then(Option::as_ref), nth));
            since = Some(since.map_or(held.since, |since| since.min(held.since)));
            due = [due, held.due].into_iter().flatten().min();
        }
        let Some(since) = since else {
            return TurnAt::Missing(NoNumbers::NoTrack);
        };
        let plain: Vec<f64> = numbers.iter().map(|(number, _)| number.map_or(f64::NAN, |number| number.number)).collect();
        let is_own_unit = matches!(self.of.form, FormOwned::Angles { unit: None, .. });
        let read = |(number, nth): &(Option<&HeldNumber>, usize)| {
            let radians = if is_own_unit { self.radians_of(*number, *nth) } else { 1.0 };
            number.map_or(f64::NAN, |number| number.number * radians)
        };
        match self.of.pose(&numbers.iter().map(read).collect::<Vec<_>>(), 1.0) {
            Ok(pose) => TurnAt::Held(Stands { pose, numbers: plain, since, due }),
            Err(fault) => TurnAt::NoTurn { fault, numbers: plain },
        }
    }

    /// The radians in one of `number`, the one at `nth` of the convention: by the unit it came with, else by that of its track.
    fn radians_of(&self, number: Option<&HeldNumber>, nth: usize) -> f64 {
        let told = number.and_then(|number| radians_per(&number.unit));
        told.or_else(|| self.radians.get(nth).copied()).unwrap_or(1.0)
    }
}

/// What the project of `store` keeps of how the track of `facts` says orientations, checked; `None` where it keeps nothing.
fn kept_of(store: &Store, tracks: &Tracks, facts: &TrackFacts) -> Result<Option<TrackOrientationsOwned>, NoConvention> {
    let Some(value) = store.path_value(&path_of(facts.id)) else {
        return Ok(None);
    };
    let kept = TrackOrientationsOwned::read(&value).map_err(|why| NoConvention::Unusable(why.to_string()))?;
    check(&kept, tracks, facts)?;
    Ok(Some(kept))
}

/// The first orientation that the names of `parts` say.
fn named_by(parts: &[OrientationPart]) -> Option<OrientationOwned> {
    let parts: Vec<_> = parts.iter().map(|part| part.part.clone()).collect();
    recognise(&parts).into_iter().next()
}

/// The numbers of the other tracks that `of` reads, each named with its track.
fn parts_of_others(
    store: &Store,
    tracks: &Tracks,
    (of, decoders): (&OrientationOwned, &Decoders),
) -> Result<Vec<OrientationPart>, NoConvention> {
    let mut parts = Vec::new();
    for other in of.form.sources().into_iter().filter_map(|source| source.track) {
        if let Some(facts) = tracks.get(LaneTrack::of(other)) {
            parts.extend(parts_of(store, facts, decoders)?.1.into_iter().map(|part| part.of(other)));
        }
    }
    Ok(parts)
}

/// The name that lanes draw the model of `of` by, one of a track with the label `label`.
fn model_name(label: &str, of: &OrientationOwned) -> String {
    if of.name.is_empty() {
        label.to_owned()
    } else {
        format!("{label}.{}", of.name)
    }
}

/// Where the number `source` of the convention of `own` is read.
fn wanted(source: &SourceOwned, own: TrackId) -> TrackNumbersWanted {
    let pick = match &source.at {
        PartAtOwned::Channel(channel) => u16::try_from(*channel).ok().map(|channel| NumberPick::Channel(Index::new(channel))),
        PartAtOwned::Field(path) => Some(NumberPick::Field(path.clone())),
        PartAtOwned::Unknown(_) => None,
    };
    TrackNumbersWanted {
        track: source.track.unwrap_or(own),
        picks: pick.into_iter().collect(),
    }
}

/// What pictures know of the track of `facts`, and its numbers, as its lane names them.
fn parts_of(store: &Store, facts: &TrackFacts, decoders: &Decoders) -> Result<(IconTrack, Vec<OrientationPart>), NoConvention> {
    let described = store.described(facts.run)?;
    let def = described.track_by_id(facts.id).ok_or(NoConvention::NoTrack)?;
    let mut track = IconTrack { label: facts.label.clone(), ..IconTrack::of_def(def) };
    if let Some(look) = decoders.series_look(&facts.label) {
        track.names.clone_from(&look.names);
        track.unit.clone_from(&look.unit);
        track.wrap = look.wrap;
    }
    let parts = if IconTrack::drawable(def) {
        orientation_parts(def, &track, (&described.bundles, &|version| decoders.known_types().resolve(version)))
    } else {
        Vec::new()
    };
    Ok((track, parts))
}

/// Refuses `kept`, the convention of the track of `own`, where a track or a channel it reads is not among `tracks`.
fn check(kept: &TrackOrientationsOwned, tracks: &Tracks, own: &TrackFacts) -> Result<(), NoConvention> {
    let other = |track: TrackId| tracks.get(LaneTrack::of(track));
    let channels = |track: Option<TrackId>| match track.map_or(Some(own), other)?.kind {
        TrackShape::Series { channels } => Some(u32::from(channels)),
        _ => None,
    };
    let checked = kept.check_tracks(own.id, |track| other(track).is_some());
    checked
        .and_then(|()| kept.check_channels(channels))
        .map_err(|why| NoConvention::Unusable(why.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Nanos;

    const TRACK: TrackId = TrackId(7);

    fn at(seconds: i64) -> SessionTime {
        SessionTime::new(Nanos::new(seconds * 1_000_000_000))
    }

    fn quaternion() -> Convention {
        let of = wxyz();
        let wanted: Vec<_> = of.form.sources().into_iter().map(|source| wanted(source, TRACK)).collect();
        Convention {
            of,
            model: "imu".to_owned(),
            is_kept: true,
            others: Count::new(0),
            radians: vec![1.0; wanted.len()],
            wanted,
        }
    }

    fn said(number: f64, (since, due): (i64, i64)) -> NumbersAt {
        NumbersAt::Held(sw_track_reads::HeldNumbers {
            numbers: vec![Some(HeldNumber { number, unit: String::new() })],
            since: at(since),
            clock_error: None,
            due: Some(at(due)),
        })
    }

    #[test]
    fn the_oldest_number_gives_the_age_and_the_first_one_due_says_that_it_is_late() {
        let numbers = [said(1.0, (4, 6)), said(0.0, (3, 7)), said(0.0, (4, 5)), said(0.0, (4, 6))];
        let TurnAt::Held(stands) = quaternion().turn_of(&numbers) else {
            panic!("a turn")
        };
        assert_eq!((stands.since, stands.due), (at(3), Some(at(5))));
        assert!(!stands.is_late(at(5)));
        assert!(stands.is_late(at(6)));
        assert_eq!(stands.numbers, [1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_gap_in_one_number_and_a_length_of_zero_give_no_turn() {
        let held = said(1.0, (4, 6));
        let gap = [held.clone(), NumbersAt::Missing(NoNumbers::Gap), held.clone(), held];
        assert_eq!(quaternion().turn_of(&gap), TurnAt::Missing(NoNumbers::Gap));
        let zero = vec![said(0.0, (4, 6)); 4];
        assert!(matches!(quaternion().turn_of(&zero), TurnAt::NoTurn { fault: Fault::Zero, .. }));
    }

    #[test]
    fn a_wrong_length_is_told_beside_the_turn() {
        let numbers = [0.5, 0.0, 0.0, 0.5].map(|number| said(number, (4, 6)));
        let TurnAt::Held(stands) = quaternion().turn_of(&numbers) else {
            panic!("a turn")
        };
        assert_eq!(stands.pose.off.map(|off| off.to_string()).as_deref(), Some("length 0.71, not a rotation"));
    }
}
