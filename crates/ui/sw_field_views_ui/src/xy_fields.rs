//! Fields of tracks on the axes of an XY view (TL-383). Each side is read as changes, numbers that hold until the next one: a
//! field from the items of its track, a channel from its samples. The path has a point wherever one side changes and both hold
//! a number, read a step a frame like the path of two channels.

use crate::xy_read::{PairRead, XyFailure};
use eventfull_timeline::xy::XyLayer;
use eventfull_view::xy::XyPath;
use std::collections::VecDeque;
use std::sync::Arc;
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Item;
use sw_api_types::{RunId, SeriesChannel, TrackId, TrackPair};
use sw_capture::eventfull_store::{LaneTrack, TrackShape};
use sw_capture::{Captures, Tick};
use sw_commands::Commands;
use sw_lane_split::{Field, Fields, Numbers, RunEnds, with_lane};
use sw_settings::XySamplesMax;

/// The most items of a track that a frame reads for a side.
const STEP_ITEMS_MAX: Count<Item, u64> = Count::new(1 << 13);

/// What an axis shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shows {
    /// A channel of a series.
    Channel(SeriesChannel),
    /// The field at the path in the items of the track.
    Field(TrackId, String),
}

/// What the axes of the views bound to `bound` show, the one across first, for a view that draws `pair`: its channels, or the
/// fields the project puts in their place.
pub fn on_axes(captures: &Captures, bound: TrackPair, pair: TrackPair) -> [Shows; 2] {
    let axes = sw_commands::fields_shown(captures).axes;
    let is_of = |stored: &sw_items::field_view::BoundChannel, channel: SeriesChannel| {
        (stored.run, stored.track, stored.channel) == (channel.run, channel.track, channel.channel)
    };
    let shows = |is_up: bool, own: SeriesChannel, other: SeriesChannel| {
        let on = axes.iter().find(|on| on.is_up == is_up && is_of(&on.x, bound.x) && is_of(&on.y, bound.y));
        on.map_or(Shows::Channel(own), |on| found(captures, (on.field.track, on.field.path.as_str()), other.run))
    };
    [shows(false, pair.x, pair.y), shows(true, pair.y, pair.x)]
}

/// The field at `path` of `track`: a channel where the track is a series, of `run` where that has it, else of its newest run.
fn found(captures: &Captures, (track, path): (TrackId, &str), run: RunId) -> Shows {
    let field = || Shows::Field(track, path.to_owned());
    let Ok(tracks) = captures.lanes() else { return field() };
    let Some(facts) = tracks.get(LaneTrack::of(track)) else {
        return field();
    };
    if !matches!(facts.kind, TrackShape::Series { .. }) {
        return field();
    }
    let has = captures.store().described(run).is_ok_and(|run| run.track_by_id(track).is_some());
    let channel = if path.is_empty() { Some(0) } else { path.parse().ok() };
    channel.map_or_else(field, |channel| {
        Shows::Channel(SeriesChannel { run: if has { run } else { facts.run }, track, channel })
    })
}

/// The pair of channels that `shows` is; `None` where an axis shows a field.
pub fn pair_of(shows: &[Shows; 2]) -> Option<TrackPair> {
    match shows {
        [Shows::Channel(x), Shows::Channel(y)] => Some(TrackPair { x: *x, y: *y }),
        _ => None,
    }
}

/// The runs that `shows` grows with.
pub fn runs_of(captures: &Captures, shows: &[Shows; 2]) -> Vec<RunId> {
    let newest = |track: TrackId| Some(captures.lanes().ok()?.get(LaneTrack::of(track))?.run);
    let run = |shows: &Shows| match shows {
        Shows::Channel(channel) => Some(channel.run),
        Shows::Field(track, _) => newest(*track),
    };
    shows.iter().filter_map(run).collect()
}

/// What an axis is called.
pub fn label(captures: &Captures, shows: &Shows) -> String {
    match shows {
        Shows::Channel(channel) => sw_jobs::xy::channel_label(captures, *channel),
        Shows::Field(track, path) => {
            let tracks = captures.lanes().ok();
            let facts = tracks.as_ref().and_then(|tracks| tracks.get(LaneTrack::of(*track)));
            let name = facts.map_or("a track that is gone", |facts| facts.display.as_str());
            if path.is_empty() {
                name.to_owned()
            } else {
                format!("{name}: {path}")
            }
        }
    }
}

/// The numbers of one side, in order of time, as far as they are read.
#[derive(Debug, Default)]
struct Changes {
    /// From when on each holds; `None` where nothing is known from then on.
    ahead: VecDeque<(Tick, Option<f64>)>,
    /// What holds now.
    held: Option<f64>,
    /// Up to where nothing is to come any more.
    known: Option<Tick>,
}

impl Changes {
    /// Takes the changes up to `at`.
    fn go_to(&mut self, at: Tick) {
        while let Some((_, number)) = self.ahead.pop_front_if(|(tick, _)| *tick <= at) {
            self.held = number;
        }
    }
}

/// A field, read item by item.
struct Items {
    fields: Arc<Fields>,
    field: Field,
    track: TrackId,
    /// The runs of the lane the places are of; other ones are read from the start.
    runs: Vec<RunId>,
    ends: RunEnds,
    taken: Taken,
}

/// How far the items of a field are read.
#[derive(Debug, Default)]
struct Taken {
    /// The place of the item after those read, and how many there are from it on.
    next: u64,
    left: u64,
    /// The last change taken.
    last: Option<Tick>,
    /// From when on the last number read is no longer known.
    known_to: Option<Tick>,
}

/// A channel, read as the path of the channel against itself.
struct Samples {
    read: PairRead,
    path: XyPath,
    taken: usize,
}

enum Source {
    Items(Box<Items>),
    Samples(Box<Samples>),
}

struct Side {
    source: Source,
    changes: Changes,
}

/// The path of an XY view with a field on an axis, read on while its runs are written.
pub struct FieldPath {
    sides: [Side; 2],
    /// The last point is joined by the next one.
    is_joined: bool,
    /// The points of the path, and the most it takes, as of the last read.
    has: usize,
    max: u64,
    /// The lanes are of other runs than when the read began.
    moved: bool,
}

impl Items {
    fn new((commands, captures): (&Commands, &Captures), (track, path): (TrackId, &str)) -> Result<Self, XyFailure> {
        let gone = || XyFailure::Gone(label(captures, &Shows::Field(track, path.to_owned())));
        let tracks = captures.lanes()?;
        let facts = tracks.get(LaneTrack::of(track)).ok_or_else(gone)?;
        let fields = Fields::of(captures.store(), &commands.lane_decoders(), facts)?.ok_or_else(gone)?;
        let field = fields.get(path).filter(|field| field.is_number()).ok_or_else(gone)?.clone();
        Ok(Self {
            fields: Arc::new(fields),
            field,
            track,
            runs: Vec::new(),
            ends: RunEnds::default(),
            taken: Taken::default(),
        })
    }

    /// Reads the next items into `changes`. Whether the lane is still of the same runs.
    fn read(&mut self, captures: &Captures, changes: &mut Changes, grows: bool) -> Result<bool, XyFailure> {
        let tracks = captures.lanes()?;
        let Some(facts) = tracks.get(LaneTrack::of(self.track)) else {
            return Ok(false);
        };
        let Self { fields, field, runs, ends, taken, .. } = self;
        let read = with_lane(captures.store(), facts, ends, |lane| {
            if runs.is_empty() {
                *runs = lane.runs().to_vec();
            }
            if runs != lane.runs() {
                return Ok(None);
            }
            // the last item again: only now is it told until when it held
            fields.read(lane, field, (taken.next.saturating_sub(1), STEP_ITEMS_MAX.get())).map(Some)
        })?;
        let Some(read) = read else { return Ok(false) };
        taken.take(read, changes, grows);
        Ok(true)
    }
}

impl Taken {
    /// Adds what was `read` to `changes`: the first number may be the last one taken before.
    fn take(&mut self, read: Numbers, changes: &mut Changes, grows: bool) {
        let Numbers { changes: new, next, left, known_to } = read;
        (self.next, self.left) = (next, left);
        let taken = self.last;
        changes
            .ahead
            .extend(new.into_iter().skip_while(|(tick, _)| taken.is_some_and(|taken| *tick <= taken)));
        self.last = changes.ahead.back().map(|(tick, _)| *tick).max(self.last);
        self.known_to = known_to.or(self.known_to);
        changes.known = if left > 0 {
            self.last
        } else if grows {
            // the edge of what is written moves on with the run
            known_to.or(self.last).max(changes.known)
        } else {
            let end = self.known_to.take().filter(|to| self.last.is_some_and(|last| last < *to));
            changes.ahead.extend(end.map(|to| (to, None)));
            Some(Tick(i64::MAX))
        };
    }
}

impl Samples {
    /// Takes the samples read since the last call into `changes`.
    fn take(&mut self, changes: &mut Changes, grows: bool) {
        let ticks = self.path.ticks();
        for at in self.taken..ticks.len() {
            let (Some(tick), Some([value, _])) = (self.path.tick(at), self.path.point(at)) else {
                continue;
            };
            if at > 0
                && self.path.pieces().binary_search(&at).is_ok()
                && let Some(before) = self.path.tick(at - 1)
            {
                changes.ahead.push_back((Tick(before.0.saturating_add(1)), None));
            }
            changes.ahead.push_back((tick, Some(value)));
        }
        let is_new = self.taken < ticks.len();
        self.taken = ticks.len();
        let last = ticks.last().map(|tick| Tick(*tick));
        if grows || self.read.goes_on() {
            changes.known = last;
        } else {
            if is_new {
                changes.ahead.extend(last.map(|last| (Tick(last.0.saturating_add(1)), None)));
            }
            changes.known = Some(Tick(i64::MAX));
        }
    }
}

impl Side {
    fn new(from: (&Commands, &Captures), shows: &Shows, (grows, max): (bool, XySamplesMax)) -> Result<Self, XyFailure> {
        let mut changes = Changes::default();
        let source = match shows {
            Shows::Field(track, path) => {
                let mut items = Items::new(from, (*track, path))?;
                items.read(from.1, &mut changes, grows)?;
                Source::Items(Box::new(items))
            }
            Shows::Channel(channel) => {
                let (read, layer) = PairRead::begin(from.1, TrackPair { x: *channel, y: *channel }, (grows, max))?;
                let mut samples = Samples { read, path: Arc::unwrap_or_clone(layer.path), taken: 0 };
                samples.take(&mut changes, grows);
                Source::Samples(Box::new(samples))
            }
        };
        Ok(Self { source, changes })
    }

    /// Reads a step more. Whether it goes on from what was read before.
    fn read(&mut self, captures: &Captures, (grows, max): (bool, XySamplesMax)) -> Result<bool, XyFailure> {
        match &mut self.source {
            Source::Items(items) => items.read(captures, &mut self.changes, grows),
            Source::Samples(samples) => {
                samples.read.read_on(captures, &mut samples.path, (grows, max))?;
                samples.take(&mut self.changes, grows);
                Ok(true)
            }
        }
    }

    /// Whether there is more to read now.
    fn goes_on(&self) -> bool {
        match &self.source {
            Source::Items(items) => items.taken.left > 0,
            Source::Samples(samples) => samples.read.done().is_some(),
        }
    }
}

impl FieldPath {
    /// Reads the first step of the path of what `shows` says, in `captures`, with its name.
    ///
    /// # Errors
    ///
    /// The store does not read, a field is gone, or a channel is no series of real numbers.
    pub fn begin(
        from: (&Commands, &Captures),
        shows: &[Shows; 2],
        (grows, max): (bool, XySamplesMax),
    ) -> Result<(Self, XyLayer), XyFailure> {
        let [x, y] = shows;
        let sides = [Side::new(from, x, (grows, max))?, Side::new(from, y, (grows, max))?];
        let mut read = Self { sides, is_joined: false, has: 0, max: 0, moved: false };
        let mut path = XyPath::new(false);
        read.join(&mut path, max)?;
        let name = format!("{} against {}", label(from.1, x), label(from.1, y));
        Ok((read, XyLayer { name, path: Arc::new(path) }))
    }

    /// Adds the next points to `path`, a step of them, until it has `max`.
    ///
    /// # Errors
    ///
    /// As [Self::begin]; the path is then read from its start again.
    pub fn read_on(&mut self, captures: &Captures, path: &mut XyPath, (grows, max): (bool, XySamplesMax)) -> Result<(), XyFailure> {
        let is_full = path.len() as u64 >= u64::from(max.samples().get());
        for side in &mut self.sides {
            // a full path takes no more, and what waits for it is not to grow
            if !is_full && side.changes.ahead.len() as u64 <= 2 * STEP_ITEMS_MAX.get() {
                self.moved |= !side.read(captures, (grows, max))?;
            }
        }
        self.join(path, max)
    }

    /// Adds the points both sides are read up to.
    fn join(&mut self, path: &mut XyPath, max: XySamplesMax) -> Result<(), XyFailure> {
        self.max = u64::from(max.samples().get());
        let [x, y] = &mut self.sides;
        let (x, y) = (&mut x.changes, &mut y.changes);
        if let (Some(x_known), Some(y_known)) = (x.known, y.known) {
            let known = x_known.min(y_known);
            while (path.len() as u64) < self.max {
                let next = [x.ahead.front(), y.ahead.front()].into_iter().flatten().map(|(tick, _)| *tick).min();
                let Some(at) = next.filter(|at| *at <= known) else { break };
                x.go_to(at);
                y.go_to(at);
                if let (Some(across), Some(up)) = (x.held, y.held) {
                    path.push(at, across, up, None).map_err(eventfull_view::xy::XyError::from)?;
                    self.is_joined = true;
                } else if self.is_joined {
                    path.cut();
                    self.is_joined = false;
                }
            }
        }
        self.has = path.len();
        Ok(())
    }

    /// Whether a lane is of other runs than when the read began: the path is then read from its start again.
    pub fn moved(&self) -> bool {
        self.moved
    }

    /// How much of the path is read, 0 to 1, until it has all it takes of what there is.
    pub fn done(&self) -> Option<f32> {
        if self.limit().is_some() || !self.sides.iter().any(Side::goes_on) {
            return None;
        }
        let parts = self.sides.iter().map(|side| match &side.source {
            Source::Items(items) => items.taken.next as f64 / (items.taken.next.saturating_add(items.taken.left).max(1)) as f64,
            Source::Samples(samples) => f64::from(samples.read.done().unwrap_or(1.0)),
        });
        Some(parts.fold(1.0, f64::min) as f32)
    }

    /// Whether more frames read on, though no run grows.
    pub fn goes_on(&self) -> bool {
        self.sides.iter().any(Side::goes_on) || self.limit().is_some()
    }

    /// What the view says once the path has the most points it takes.
    pub fn limit(&self) -> Option<String> {
        (self.has as u64 >= self.max && self.max > 0).then(|| {
            format!(
                "This view draws the first {} points: more would pass the limit of the setting timeline.xy_samples_max. Raise it in \
                 Settings, Timeline; a path takes about 20 bytes of memory a point.",
                self.has
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(changes: &[(i64, f64)], (next, left): (u64, u64), known_to: Option<i64>) -> Numbers {
        Numbers {
            changes: changes.iter().map(|(tick, number)| (Tick(*tick), Some(*number))).collect(),
            next,
            left,
            known_to: known_to.map(Tick),
        }
    }

    #[test]
    fn a_field_is_read_in_steps_and_ends_with_its_run() {
        let (mut taken, mut changes) = (Taken::default(), Changes::default());
        taken.take(read(&[(1, 5.0), (4, 6.0)], (2, 1), None), &mut changes, false);
        assert_eq!(changes.known, Some(Tick(4)), "an item is still to come");
        // the last item is read again
        taken.take(read(&[(4, 6.0), (9, 7.0)], (3, 0), Some(12)), &mut changes, false);
        let told = [(Tick(1), Some(5.0)), (Tick(4), Some(6.0)), (Tick(9), Some(7.0)), (Tick(12), None)];
        assert_eq!(changes.ahead, told);
        assert_eq!(changes.known, Some(Tick(i64::MAX)));
    }

    #[test]
    fn a_number_of_a_run_written_now_is_known_up_to_its_edge() {
        let (mut taken, mut changes) = (Taken::default(), Changes::default());
        taken.take(read(&[(1, 5.0)], (1, 0), Some(3)), &mut changes, true);
        assert_eq!(changes.known, Some(Tick(3)));
        taken.take(read(&[(1, 5.0)], (1, 0), Some(8)), &mut changes, true);
        assert_eq!((changes.known, changes.ahead.len()), (Some(Tick(8)), 1), "it holds on: no gap at the edge before");
    }

    #[test]
    fn a_number_holds_until_the_next_change() {
        let mut changes = Changes::default();
        changes.ahead.extend([(Tick(1), Some(5.0)), (Tick(4), None), (Tick(9), Some(7.0))]);
        for (at, held) in [(0, None), (1, Some(5.0)), (3, Some(5.0)), (4, None), (20, Some(7.0))] {
            changes.go_to(Tick(at));
            assert_eq!(changes.held, held, "at {at}");
        }
    }
}
