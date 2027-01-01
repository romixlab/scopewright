//! Finds from the data of a project what the numbers of a track mean as an orientation (TL-386): reads moments spread over its
//! recordings, with the accelerometer and the gyroscope of the same device, and ranks the conventions by them.
//!
//! Nothing is kept here: a person picks one of the answers.

use crate::candidates::{Asked, Part};
use crate::fit::{Doubt, Moment, Ranking, Turning, rank};
pub use crate::sensors::Sensor;
use crate::sensors::{any_three, axes_of, is_without_gravity};
use crate::{Convention, NoConvention, parts_of, parts_of_others, wanted};
use core::fmt;
use eventfull_orientation::{OrientationOwned, SourceOwned, recognise};
use eventfull_view::decode::Decoders;
use eventfull_view::icons::{IconTrack, OrientationPart};
use eventfull_view::series::radians_per;
use std::sync::Arc;
use sw_api_types::{SessionSpan, SessionTime, TimeRange, TrackId};
use sw_capture::eventfull_store::{LaneTrack, Store, TrackFacts, Tracks};
use sw_capture::{Captures, DEVICE_DIMENSION};
use sw_capture_api::CaptureError;
use sw_track_reads::{HeldNumbers, NumbersAt, TIMES_MAX, TrackHost, TrackNumbersWanted, extents_of, numbers_of_tracks_at};
use wire_weaver::call::CallError;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// How many moments are looked at, spread evenly over the recordings.
pub const MOMENTS: Count<Item, u32> = Count::new(400);
/// From a moment to the later one that tells how the sensor turns.
const LATER: SessionSpan = SessionSpan::new(100_000_000);
/// The most that two numbers of one moment may be apart.
const APART_MAX: SessionSpan = SessionSpan::new(100_000_000);

const _: () = assert!(MOMENTS.get() as usize * 2 <= TIMES_MAX, "each moment is two times of one read");

/// What is looked for, and where.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Search {
    /// The track whose numbers say an orientation.
    pub track: TrackId,
    /// The time to look at; `None` for all its recordings.
    pub range: Option<TimeRange>,
    /// The track of its accelerometer; `None` for the one of the same device.
    pub accelerometer: Option<TrackId>,
    /// The track of its gyroscope; `None` for the one of the same device.
    pub gyroscope: Option<TrackId>,
}

/// What a search found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The conventions by how well they fit, each with the name, the frame and the mounting that the track has now.
    pub ranking: Ranking,
    /// The track of the accelerometer they were compared with; `None` where there is none.
    pub accelerometer: Option<TrackId>,
    /// The track of the gyroscope; `None` where there is none.
    pub gyroscope: Option<TrackId>,
}

/// Why nothing was looked for.
#[derive(Debug)]
pub enum NoSearch {
    /// The track, or what the project keeps of it, cannot be used.
    Convention(NoConvention),
    /// The track has so many numbers, which are no orientation by themselves.
    Numbers(Count<Item, u32>),
    /// The track named as a sensor is not there, or does not have its three numbers.
    Sensor(Sensor),
    /// The tracks do not read.
    Unread(CallError<CaptureError>),
}

impl fmt::Display for NoSearch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Convention(why) => write!(f, "{why}"),
            Self::Numbers(many) => write!(
                f,
                "the track has {} numbers: four of a quaternion, three angles or nine of a matrix can be looked at. Say which of its \
                 numbers they are, by any convention, and look again",
                many.get()
            ),
            Self::Sensor(which) => write!(f, "the track named as its {} has no three numbers of one", which.name()),
            Self::Unread(why) => write!(f, "the tracks do not read: {why}"),
        }
    }
}

impl std::error::Error for NoSearch {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Convention(why) => Some(why),
            Self::Numbers(_) | Self::Sensor(_) | Self::Unread(_) => None,
        }
    }
}

impl From<NoConvention> for NoSearch {
    fn from(why: NoConvention) -> Self {
        Self::Convention(why)
    }
}

/// Looks in the project of `captures`, read through `session`, for what `search` asks. `decoders` are those of its lanes. It reads
/// many items and compares many conventions, so it runs off a window's thread.
///
/// # Errors
///
/// [NoSearch] where there is nothing to look at. That the data does not decide is no error: the ranking says so.
pub fn find(session: &impl TrackHost, (captures, decoders): (&Captures, &Decoders), search: &Search) -> Result<Found, NoSearch> {
    let place = Place::of(captures, decoders, search.track)?;
    let numbers = place.numbers()?;
    let accelerometer = place.sensor(Sensor::Accelerometer, search.accelerometer, &numbers)?;
    let gyroscope = place.sensor(Sensor::Gyroscope, search.gyroscope, &numbers)?;
    let extents = extents_of(session, search.track).map_err(NoSearch::Unread)?;
    let times = times(&extents, search.range);
    let sources = numbers.parts.iter().map(|(part, _)| &part.source);
    let sensors = [&accelerometer, &gyroscope].map(|sensor| sensor.iter().flat_map(|(_, axes)| axes));
    let asked: Vec<TrackNumbersWanted> = sources.chain(sensors.into_iter().flatten()).map(|at| wanted(at, search.track)).collect();
    let said = numbers_of_tracks_at(session, &times, &asked).map_err(NoSearch::Unread)?;
    let split = Split {
        numbers: numbers.parts.len(),
        has_accelerometer: accelerometer.is_some(),
    };
    let rows: Vec<Option<Row>> = said.iter().map(|said| split.row(said)).collect();
    let (asked, radians) = numbers.asked(&said);
    let mut ranking = rank(&asked, &moments(&rows, &radians));
    if accelerometer.is_some() && ranking.doubt == Some(Doubt::NoAccelerometer) {
        // there is one, and it says nothing beside the numbers
        ranking.doubt = Some(Doubt::TooFew(Count::new(0)));
    }
    for fit in &mut ranking.fits {
        place.dress(&mut fit.of);
    }
    Ok(Found {
        ranking,
        accelerometer: accelerometer.map(|(track, _)| track),
        gyroscope: gyroscope.map(|(track, _)| track),
    })
}

/// Whether the numbers of `track` can be looked at by [find].
///
/// # Errors
///
/// [NoSearch] with the reason why not.
pub fn may_find(captures: &Captures, decoders: &Decoders, track: TrackId) -> Result<(), NoSearch> {
    Place::of(captures, decoders, track)?.numbers().map(drop)
}

/// The track asked about, among those of its project.
struct Place<'a> {
    store: &'a Store,
    decoders: &'a Decoders,
    tracks: Arc<Tracks>,
    facts: TrackFacts,
    /// What pictures know of it, and its own numbers.
    own: (IconTrack, Vec<OrientationPart>),
    /// What they mean now; `None` where nobody said it.
    now: Option<OrientationOwned>,
}

/// The numbers whose convention is looked for.
struct Numbers {
    /// Each with the radians in one of it, where the track tells that.
    parts: Vec<(Part, Option<f64>)>,
    /// Whether their names say which is which.
    is_named: bool,
}

/// A track that holds a sensor, and its numbers about X, Y and Z.
type Axes = (TrackId, [SourceOwned; 3]);

impl<'a> Place<'a> {
    fn of(captures: &'a Captures, decoders: &'a Decoders, track: TrackId) -> Result<Self, NoSearch> {
        let store = captures.store();
        let tracks = captures.lanes().map_err(NoConvention::from)?;
        let facts = tracks.get(LaneTrack::of(track)).ok_or(NoConvention::NoTrack)?.clone();
        let own = parts_of(store, &facts, decoders)?;
        let now = match Convention::of(captures, decoders, track) {
            Ok(convention) => Some(convention.orientation().clone()),
            Err(NoConvention::NotSaid) => None,
            Err(why) => return Err(why.into()),
        };
        Ok(Self { store, decoders, tracks, facts, own, now })
    }

    /// The numbers to look at: those the track says an orientation with now, else all it has.
    fn numbers(&self) -> Result<Numbers, NoSearch> {
        let mut all = self.own.1.clone();
        if let Some(now) = &self.now {
            all.extend(parts_of_others(self.store, &self.tracks, (now, self.decoders))?);
        }
        let of_now = self
            .now
            .as_ref()
            .map(|now| now.form.sources().into_iter().map(|source| self.plain(source)).collect());
        let mut chosen: Vec<SourceOwned> = of_now.unwrap_or_else(|| all.iter().map(|part| part.part.source.clone()).collect());
        if !matches!(chosen.len(), 3 | 4 | 9) {
            return Err(NoSearch::Numbers(Count::new(u32::try_from(chosen.len()).unwrap_or(u32::MAX))));
        }
        let names: Vec<_> = all.iter().map(|part| part.part.clone()).collect();
        let named = recognise(&names).into_iter().map(|of| of.form.sources().into_iter().cloned().collect::<Vec<_>>());
        let named = named
            .into_iter()
            .find(|named| named.len() == chosen.len() && named.iter().all(|one| chosen.contains(one)));
        let is_named = named.is_some();
        match named {
            Some(named) => chosen = named,
            None => chosen.sort_by_key(|source| all.iter().position(|part| part.part.source == *source)),
        }
        let part = |source: SourceOwned| {
            let known = all.iter().find(|part| part.part.source == source);
            let name = known.map(|part| part.part.name.clone()).unwrap_or_default();
            (Part { source, name }, known.and_then(|part| part.radians))
        };
        Ok(Numbers { parts: chosen.into_iter().map(part).collect(), is_named })
    }

    /// `source` as the numbers of the track are told: one of its own names no track.
    fn plain(&self, source: &SourceOwned) -> SourceOwned {
        let track = source.track.filter(|track| *track != self.facts.id);
        SourceOwned { track, at: source.at.clone() }
    }

    /// The numbers of `sensor`: on the track a person `named`, else beside `numbers` on the track itself, else on another track of the
    /// same device in the same recording.
    fn sensor(&self, sensor: Sensor, named: Option<TrackId>, numbers: &Numbers) -> Result<Option<Axes>, NoSearch> {
        if let Some(track) = named {
            let refused = || NoSearch::Sensor(sensor);
            let facts = self.tracks.get(LaneTrack::of(track)).ok_or_else(refused)?;
            let (icons, parts) = parts_of(self.store, facts, self.decoders)?;
            let axes = axes_of(sensor, (&facts.label, icons.unit.symbol()), &parts).or_else(|| any_three(&parts));
            return Ok(Some((track, axes.ok_or_else(refused)?.map(|source| source.of(track)))));
        }
        let (icons, parts) = &self.own;
        let is_other = |part: &&OrientationPart| !numbers.parts.iter().any(|(own, _)| own.source == part.part.source);
        let beside: Vec<OrientationPart> = parts.iter().filter(is_other).cloned().collect();
        if let Some(axes) = axes_of(sensor, (&self.facts.label, icons.unit.symbol()), &beside) {
            return Ok(Some((self.facts.id, axes)));
        }
        let mut others: Vec<&TrackFacts> = self.tracks.facts().filter(|other| self.is_beside(other)).collect();
        others.sort_by_cached_key(|other| (is_without_gravity(&other.label), other.label.clone(), other.id.0));
        // a track whose definition does not read is no sensor to compare with
        Ok(others.into_iter().find_map(|other| {
            let (icons, parts) = parts_of(self.store, other, self.decoders).ok()?;
            let axes = axes_of(sensor, (&other.label, icons.unit.symbol()), &parts)?;
            Some((other.id, axes.map(|source| source.of(other.id))))
        }))
    }

    /// Whether `other` is another track of the same device in the same recording.
    fn is_beside(&self, other: &TrackFacts) -> bool {
        let device = |facts: &TrackFacts| facts.dimensions.iter().find(|(name, _)| name == DEVICE_DIMENSION).map(|(_, role)| role.clone());
        other.id != self.facts.id
            && other.run == self.facts.run
            && other.project == self.facts.project
            && device(other) == device(&self.facts)
    }

    /// Gives `of` the name, the frame and the mounting that the track has now: what the numbers mean does not change them.
    fn dress(&self, of: &mut OrientationOwned) {
        if let Some(now) = &self.now {
            of.name.clone_from(&now.name);
            of.frame.clone_from(&now.frame);
            of.mounting = now.mounting;
        }
    }
}

impl Numbers {
    /// What is asked of the numbers that `said` tells, and what each is to be multiplied with: angles whose unit is told come in radians.
    fn asked(&self, said: &[Vec<NumbersAt>]) -> (Asked, Vec<f64>) {
        let told = |(nth, (_, radians)): (usize, &(Part, Option<f64>))| {
            radians.or_else(|| said.iter().find_map(|row| held(row.get(nth)?)).and_then(|(_, unit, _)| radians_per(unit)))
        };
        let radians: Option<Vec<f64>> = self.parts.iter().enumerate().map(told).collect();
        let radians = radians.filter(|all| all.len() == 3);
        let asked = Asked {
            parts: self.parts.iter().map(|(part, _)| part.clone()).collect(),
            is_named: self.is_named,
            has_unit: radians.is_some(),
        };
        (asked, radians.unwrap_or_else(|| vec![1.0; self.parts.len()]))
    }
}

/// The times to read over `extents`, within `range` where there is one: [MOMENTS] spread evenly, each followed by the one [LATER].
fn times(extents: &[TimeRange], range: Option<TimeRange>) -> Vec<SessionTime> {
    let clipped = extents.iter().filter_map(|extent| {
        let (from, to) = range.map_or((extent.start, extent.end), |range| (extent.start.max(range.start), extent.end.min(range.end)));
        (from <= to).then(|| (from.raw(), i128::from(to.raw()) - i128::from(from.raw())))
    });
    let clipped: Vec<(i64, i128)> = clipped.collect();
    let all: i128 = clipped.iter().map(|(_, long)| long).sum();
    let moment = |nth: u32| {
        let mut on = all * i128::from(nth) / i128::from(MOMENTS.get());
        for (from, long) in &clipped {
            if on <= *long {
                return Some(i64::try_from(i128::from(*from) + on).unwrap_or(i64::MAX));
            }
            on -= long;
        }
        None
    };
    let both = |at: i64| [at, at.saturating_add(LATER.get())].map(|at| SessionTime::new(Nanos::new(at)));
    (0..MOMENTS.get()).filter_map(moment).flat_map(both).collect()
}

/// How the numbers of one time are split among what they are of.
struct Split {
    numbers: usize,
    has_accelerometer: bool,
}

/// What was read at one time.
struct Row {
    numbers: Vec<f64>,
    since: SessionTime,
    acceleration: Option<[f64; 3]>,
    rate: Option<[f64; 3]>,
}

impl Split {
    /// What `said` tells; `None` where a number of the orientation is missing.
    fn row(&self, said: &[NumbersAt]) -> Option<Row> {
        let (numbers, sensors) = said.split_at_checked(self.numbers)?;
        let (acceleration, rate) = sensors.split_at_checked(if self.has_accelerometer { 3 } else { 0 })?;
        let (numbers, since) = together(numbers)?;
        let beside = |said: &[NumbersAt]| {
            let (numbers, own) = together(said)?;
            let is_near = (own.raw() - since.raw()).abs() <= APART_MAX.get();
            <[f64; 3]>::try_from(numbers).ok().filter(|_| is_near)
        };
        Some(Row {
            numbers,
            since,
            acceleration: beside(acceleration),
            rate: beside(rate),
        })
    }
}

/// The number that `said` holds, its unit and since when.
fn held(said: &NumbersAt) -> Option<(f64, &str, SessionTime)> {
    let NumbersAt::Held(HeldNumbers { numbers, since, .. }) = said else {
        return None;
    };
    let number = numbers.first()?.as_ref()?;
    Some((number.number, &number.unit, *since))
}

/// The numbers of `said` and since when the oldest is in effect; `None` where one is missing, or they are of different moments.
fn together(said: &[NumbersAt]) -> Option<(Vec<f64>, SessionTime)> {
    let held: Vec<_> = said.iter().map(held).collect::<Option<_>>()?;
    let oldest = held.iter().map(|(.., since)| *since).min()?;
    let newest = held.iter().map(|(.., since)| *since).max()?;
    let is_one = newest.raw() - oldest.raw() <= APART_MAX.get();
    is_one.then(|| (held.into_iter().map(|(number, ..)| number).collect(), oldest))
}

/// The moments of `rows`, which are two for each: then, and a little later. Each item of a slow track counts once, at a moment that
/// tells how it turns where there is one.
fn moments(rows: &[Option<Row>], radians: &[f64]) -> Vec<Moment> {
    let mut all: Vec<Moment> = Vec::with_capacity(rows.len() / 2);
    let mut last = None;
    for pair in rows.chunks_exact(2) {
        let [Some(now), later] = pair else { continue };
        let moment = moment((now, later.as_ref()), radians);
        let is_again = last.replace(now.since) == Some(now.since);
        match all.last_mut().filter(|_| is_again) {
            Some(known) if known.turning.is_none() => *known = moment,
            Some(_) => {}
            None => all.push(moment),
        }
    }
    all
}

/// The moment of the row `now`, which turns until the row `later` where that is another item.
fn moment((now, later): (&Row, Option<&Row>), radians: &[f64]) -> Moment {
    let scaled = |numbers: &[f64]| numbers.iter().zip(radians).map(|(number, radians)| number * radians).collect::<Vec<_>>();
    let turning = later.filter(|later| later.since > now.since).and_then(|later| {
        let ([ax, ay, az], [bx, by, bz]) = (now.rate?, later.rate?);
        let rate = [f64::midpoint(ax, bx), f64::midpoint(ay, by), f64::midpoint(az, bz)];
        Some(Turning { later: scaled(&later.numbers), rate })
    });
    Moment {
        numbers: scaled(&now.numbers),
        acceleration: now.acceleration,
        turning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_track_reads::HeldNumber;

    fn at(nanoseconds: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanoseconds))
    }

    fn range(from: i64, to: i64) -> TimeRange {
        TimeRange { start: at(from), end: at(to) }
    }

    fn said(number: f64, since: i64) -> NumbersAt {
        NumbersAt::Held(HeldNumbers {
            numbers: vec![Some(HeldNumber { number, unit: "\u{b0}".to_owned() })],
            since: at(since),
            clock_error: None,
            due: None,
        })
    }

    #[test]
    fn the_moments_are_spread_over_the_recordings_and_never_between_them() {
        let many = MOMENTS.get() as usize;
        let apart = [range(0, 4_000_000), range(1_000_000_000, 1_004_000_000)];
        let all: Vec<i64> = times(&apart, None).iter().step_by(2).map(|at| at.raw()).collect();
        assert_eq!(all.len(), many);
        assert!(all.iter().all(|at| (0..=4_000_000).contains(at) || (1_000_000_000..=1_004_000_000).contains(at)));
        let in_first = all.iter().filter(|at| **at <= 4_000_000).count();
        assert!(in_first.abs_diff(many / 2) <= 1, "half of them in each: {in_first}");
        let second = times(&apart, Some(range(1_000_000_000, 2_000_000_000)));
        assert_eq!((second.len(), second.first()), (2 * many, Some(&at(1_000_000_000))));
        assert_eq!(second.get(1).map(|at| at.raw()), Some(1_000_000_000 + LATER.get()));
        assert!(times(&[], None).is_empty());
        assert!(times(&apart, Some(range(10_000_000, 20_000_000))).is_empty(), "no recording there");
    }

    #[test]
    fn an_old_sample_of_a_sensor_is_not_put_beside_a_new_one() {
        let split = Split { numbers: 1, has_accelerometer: true };
        let row = |since| split.row(&[said(5.0, 0), said(1.0, since), said(2.0, since), said(3.0, since)]);
        assert_eq!(row(APART_MAX.get()).and_then(|row| row.acceleration), Some([1.0, 2.0, 3.0]));
        assert_eq!(row(APART_MAX.get() + 1).map(|row| row.acceleration), Some(None));
        let missing = NumbersAt::Missing(sw_track_reads::NoNumbers::Gap);
        assert!(split.row(&[missing, said(1.0, 0), said(2.0, 0), said(3.0, 0)]).is_none());
    }

    #[test]
    fn a_sample_held_over_two_moments_counts_once_where_it_turns() {
        let row = |since: i64| {
            Some(Row {
                numbers: vec![180.0],
                since: at(since),
                acceleration: None,
                rate: Some([1.0, 0.0, 0.0]),
            })
        };
        let all = moments(&[row(0), row(0), row(0), row(5), row(9), None, None, row(9)], &[2.0]);
        assert_eq!(all.len(), 2, "{all:?}");
        assert_eq!(all.iter().map(|moment| moment.turning.is_some()).collect::<Vec<_>>(), [true, false]);
        let turning = moments(&[row(0), row(5)], &[2.0]).pop().and_then(|moment| moment.turning);
        assert_eq!(turning, Some(Turning { later: vec![360.0], rate: [1.0, 0.0, 0.0] }));
    }

    #[test]
    fn angles_come_in_radians_where_the_samples_tell_their_unit() {
        let part = |channel| (Part { source: SourceOwned::channel(channel), name: String::new() }, None);
        let numbers = Numbers { parts: (0..3).map(part).collect(), is_named: false };
        let (asked, radians) = numbers.asked(&[vec![said(1.0, 0), said(2.0, 0), said(3.0, 0)]]);
        assert!(asked.has_unit);
        assert!(radians.iter().all(|radians| (radians - 1.0_f64.to_radians()).abs() < 1e-12), "{radians:?}");
        assert_eq!(numbers.asked(&[]).1, [1.0; 3]);
    }
}
