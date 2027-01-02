//! Which second track an operator reads beside its first (TL-283), in which run, and why another track does not do. The
//! menu, the commands and a part computed again all ask here.

use super::Operator;
use super::units::{Made, Unit, made};
use crate::analysis::runs_over;
use crate::series::{beside, clock_of};
use eventfull_core::ItemsOwned;
use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_producers::computed::Other;
use sw_producers::series::Series;
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::samples::Scalar;

/// Why a track is not read by an operator, or not beside another.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// It is no series of numbers.
    NoSeries,
    /// Its samples lie in a media file, not in the project.
    Media,
    /// Its samples are complex numbers.
    Complex,
    /// It is the first track itself.
    Same,
    /// No lane shows it.
    Gone,
    /// It counts another clock than the first.
    OtherClock,
    /// It shares no time with the first.
    Apart,
    /// Both have several channels, each another number.
    Channels(Count<Item, u32>, Count<Item, u32>),
    /// The two measure different quantities, in words.
    Quantity(String),
}

impl Why {
    /// The reason, as an entry of the menu and a refused command say it.
    pub(super) fn words(&self) -> String {
        let words = match self {
            Self::NoSeries => "It is no series of numbers: a lane that draws samples as a line is.",
            Self::Media => "Its samples are in a media file beside the project: only samples the project holds are read.",
            Self::Complex => "Its samples are complex numbers: only real ones are computed with.",
            Self::Same => "It is this lane itself: take another one.",
            Self::Gone => "No lane shows it any more.",
            Self::OtherClock => "It counts another clock: only tracks of one clock have common times.",
            Self::Apart => "It shares no time with this lane.",
            Self::Channels(first, second) => {
                return format!(
                    "It has {} channels and this lane {}: both need as many, or one of them a single one.",
                    second.get(),
                    first.get()
                );
            }
            Self::Quantity(why) => return why.clone(),
        };
        words.to_owned()
    }
}

/// A track an operator reads, in the run it is read in.
#[derive(Debug)]
pub(super) struct Input {
    pub(super) at: TrackRef,
    channels: Count<Item, u32>,
    unit: Unit,
}

impl Input {
    /// Track `at` of `store`, as an operator that computes reads it.
    ///
    /// # Errors
    ///
    /// [Why] it is not read.
    pub(super) fn of(store: &Store, at: TrackRef) -> Result<Self, Why> {
        let series = Series::of(store, (at.run, at.track)).filter(|series| series.element.scalar() != Scalar::Bool);
        let series = series.ok_or(Why::NoSeries)?;
        if !series.held {
            return Err(Why::Media);
        }
        if !series.is_real() {
            return Err(Why::Complex);
        }
        Ok(Self { at, channels: series.channels, unit: unit_of(store, at) })
    }

    /// The track `second` read beside this one: in the run `given` where it is there and fits, else in the one that shares
    /// its time.
    ///
    /// # Errors
    ///
    /// [Why] it does not go with this one.
    pub(super) fn with(&self, store: &Store, second: TrackId, given: Option<RunId>) -> Result<Self, Why> {
        if second == self.at.track {
            return Err(Why::Same);
        }
        let other = Self::of(store, TrackRef { run: self.run_of(store, second, given)?, track: second })?;
        let one = Count::new(1);
        if self.channels != other.channels && self.channels != one && other.channels != one {
            return Err(Why::Channels(self.channels, other.channels));
        }
        Ok(other)
    }

    /// The run `second` is read in beside this track.
    fn run_of(&self, store: &Store, second: TrackId, given: Option<RunId>) -> Result<RunId, Why> {
        let clock = clock_of(store, self.at);
        let fits = |run: &RunId| clock.is_some() && clock_of(store, TrackRef { run: *run, track: second }) == clock;
        let there = given.filter(|run| (store.is_written(*run) || runs_over(store, second).contains(run)) && fits(run));
        if let Some(run) = there.or_else(|| beside(store, self.at, second)) {
            return Ok(run);
        }
        let on = runs_over(store, second);
        Err(match on.iter().find(|run| Series::of(store, (**run, second)).is_some()) {
            None if on.is_empty() => Why::Gone,
            None => Why::NoSeries,
            Some(_) if on.iter().any(fits) => Why::Apart,
            Some(_) => Why::OtherClock,
        })
    }

    /// What `operator` makes of this track and, for one of two, of `second`.
    ///
    /// # Errors
    ///
    /// [Why::Quantity] for two that are not added.
    pub(super) fn made(&self, operator: Operator, second: Option<&Self>) -> Result<Made, Why> {
        made(operator, &self.unit, second.map(|second| &second.unit)).map_err(Why::Quantity)
    }

    /// Its name in a producer's settings.
    pub(super) const fn other(&self) -> Other {
        Other { run: self.at.run, track: self.at.track }
    }
}

/// The unit the track `at` of `store` names for its values.
fn unit_of(store: &Store, at: TrackRef) -> Unit {
    let described = store.described(at.run).ok();
    let def = described.as_ref().and_then(|described| described.track_by_id(at.track));
    Unit::of(def.and_then(|def| match &def.items {
        ItemsOwned::Numbers { unit, .. } => unit.clone(),
        _ => None,
    }))
}

/// The run that `second` is read in beside `input`, as a list of the session's operators names it: the run `read` that the
/// result was made of while it is there, else the one it would be made of now.
pub(super) fn second_now(store: &Store, input: TrackRef, (second, read): (TrackId, Option<RunId>)) -> Option<TrackRef> {
    let there = |run: &RunId| store.is_written(*run) || runs_over(store, second).contains(run);
    let run = read.filter(there).or_else(|| beside(store, input, second)).or(read)?;
    Some(TrackRef { run, track: second })
}
