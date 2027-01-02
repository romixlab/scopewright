//! The path of an XY view (TL-262) read from two series channels: a step a frame, so a long run keeps no frame waiting,
//! and at most as many samples as the setting `timeline.xy_samples_max` says (TL-367).

use eventfull_time::ClockKey;
use eventfull_timeline::xy::XyLayer;
use eventfull_view::xy::{XyChannel, XyError, XyPath, XyRead, XyRuns, XyTracks};
use std::sync::Arc;
use sw_across::Across;
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Sample;
use sw_api_types::{SeriesChannel, TrackPair};
use sw_capture::eventfull_store::{HeldRun, StoreError};
use sw_capture::{Captures, ClockPlace, Tick};
use sw_settings::{TimelineSettings, XySamplesMax};

/// The most samples of each channel a frame reads.
const STEP: Count<Sample, u64> = Count::new(1 << 15);

/// Why the path of a pair could not be read.
#[derive(Debug)]
pub enum XyFailure {
    /// The store failed, a channel is no series of real numbers, or the two count different clocks.
    Read(XyError),
    /// The field of an axis, by its name, is no longer in the project, or no longer a number (TL-383).
    Gone(String),
}

impl core::fmt::Display for XyFailure {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Read(e) => e.fmt(f),
            Self::Gone(name) => write!(
                f,
                "{name} is no number of the project any more: put another field on the axis, or its channel again"
            ),
        }
    }
}

impl core::error::Error for XyFailure {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Read(e) => Some(e),
            Self::Gone(_) => None,
        }
    }
}

impl From<XyError> for XyFailure {
    fn from(e: XyError) -> Self {
        Self::Read(e)
    }
}

impl From<StoreError> for XyFailure {
    fn from(e: StoreError) -> Self {
        Self::Read(XyError::Store(e))
    }
}

/// Where clock `counts` sits on the session's clock of `captures`: the session's own on itself, a file's where the file
/// starts (FILE-13); `None` for another clock or none.
///
/// # Errors
///
/// [StoreError] when the project's clocks cannot be read.
pub fn place_of(captures: &Captures, counts: Option<ClockKey>) -> Result<Option<ClockPlace>, StoreError> {
    Ok(match counts {
        Some(key) if key == captures.clock().key() || captures.is_file_clock(key)? => captures.placement().place(key),
        _ => None,
    })
}

/// A pair's path read on while its run is written: each read takes only the samples past those read before (eventfull's
/// TL-271), at most `STEP` a channel, so a live path costs what it grew by and no frame waits for a long one.
pub struct PairRead {
    pair: TrackPair,
    /// The run of the channel across.
    held: HeldRun,
    /// The run of the one up, when it is another.
    up: Option<HeldRun>,
    read: XyRead,
    placed: Option<Placed>,
    /// The samples of the channel across as of the last read, and those of the path.
    samples: Count<Sample, u64>,
    has: u64,
    /// The most samples of the path as of the last read.
    max: u64,
    /// The samples there are past the last step.
    left: u64,
}

/// Where the ticks of a pair on a file's clock stand on the session's.
struct Placed {
    /// The file's clock.
    clock: ClockKey,
    /// Where it sits on the session's.
    place: ClockPlace,
    /// The path on the file's clock, which the read goes on in.
    path: XyPath,
}

impl PairRead {
    /// Reads the first step of the path of `pair` in the store of `captures`, its ticks on the session's clock, with its
    /// name: the channel across "against" the one up; at most `max` samples. A run that no longer `grows` is read to its
    /// end by [Self::read_on].
    ///
    /// # Errors
    ///
    /// [XyFailure] when the store fails, a channel is no series of real numbers, or the two count different clocks
    /// or a clock the session cannot place.
    pub fn begin(captures: &Captures, pair: TrackPair, (grows, max): (bool, XySamplesMax)) -> Result<(Self, XyLayer), XyFailure> {
        let store = captures.store();
        let described = store.described(pair.x.run)?;
        let def = described.track_by_id(pair.x.track).ok_or(XyError::NotSeries(pair.x.track))?;
        let counts = described
            .clocks
            .get(&def.clock.get())
            .map(|clock| store.clock_names().name(pair.x.run, clock.key()));
        let other = XyError::OtherClock { track: pair.x.track, clock: counts };
        let (Some(clock), Some(place)) = (counts, place_of(captures, counts)?) else {
            return Err(other.into());
        };
        let channel = |c: SeriesChannel| XyChannel { track: c.track, channel: c.channel };
        let tracks = XyTracks { x: channel(pair.x), y: channel(pair.y), heading: None };
        let mut read = Self {
            pair,
            held: store.read_run(pair.x.run)?,
            up: if pair.y.run == pair.x.run {
                None
            } else {
                Some(store.read_run(pair.y.run)?)
            },
            read: XyRead::new(tracks, clock),
            placed: (place != ClockPlace::SESSION).then(|| Placed { clock, place, path: XyPath::new(false) }),
            samples: Count::new(0),
            has: 0,
            max: 0,
            left: 0,
        };
        let mut path = XyPath::new(false);
        read.take(&mut path, (grows, max))?;
        let label = |c| sw_jobs::xy::channel_label(captures, c);
        let name = format!("{} against {}", label(pair.x), label(pair.y));
        Ok((read, XyLayer { name, path: Arc::new(path) }))
    }

    /// Adds to `path` the next points of the pair's runs of `captures`, a step of them, until it has `max`.
    ///
    /// # Errors
    ///
    /// As [Self::begin]; the path is then read from its start again.
    pub fn read_on(&mut self, captures: &Captures, path: &mut XyPath, (grows, max): (bool, XySamplesMax)) -> Result<(), XyFailure> {
        for held in core::iter::once(&mut self.held).chain(&mut self.up) {
            if let Some(e) = captures.store().refresh_held(held).failed {
                return Err(e.into());
            }
        }
        self.take(path, (grows, max))
    }

    /// Whether the session's clock stands elsewhere on the pair's clock than when the read began, such as a file's
    /// recording moved in time: the path is then read from its start again.
    pub fn moved(&self, captures: &Captures) -> bool {
        self.placed
            .as_ref()
            .is_some_and(|placed| captures.placement().place(placed.clock) != Some(placed.place))
    }

    /// How much of the path is read, 0 to 1, until it has all it takes of what there is.
    pub fn done(&self) -> Option<f32> {
        let whole = self.samples.get().min(self.max);
        (self.left > 0 && self.has < self.max && whole > 0).then(|| (self.has as f64 / whole as f64).min(1.0) as f32)
    }

    /// Whether more frames read on, though the run no longer grows: there are samples left, or it reached the limit,
    /// which may be raised.
    pub fn goes_on(&self) -> bool {
        self.done().is_some() || self.limit().is_some()
    }

    /// What the view says once the path has the most samples it takes and there are more.
    pub fn limit(&self) -> Option<String> {
        (self.has >= self.max && self.samples.get() > self.has).then(|| {
            format!(
                "This view draws the first {} of {} samples: more would pass the limit of the setting \
                 timeline.xy_samples_max. Raise it in Settings, Timeline; a path takes about 20 bytes of memory a sample.",
                self.has,
                self.samples.get()
            )
        })
    }

    /// Adds the next points `held` has past those read to `path`, which takes `max` at most.
    fn take(&mut self, path: &mut XyPath, (grows, max): (bool, XySamplesMax)) -> Result<(), XyFailure> {
        let (timeline, _) = self.held.chain_of(self.pair.x.track).series_timeline(self.pair.x.track)?;
        let there = timeline.stretches().iter().map(|s| s.end_item.get().saturating_sub(s.first_item.get())).sum();
        self.samples = Count::new(there);
        self.max = max.samples().get().into();
        let from = self.placed.as_ref().map_or(path.len(), |placed| placed.path.len());
        let into = self.placed.as_mut().map_or(&mut *path, |placed| &mut placed.path);
        // a step makes at most as many points as it reads samples across
        let step = STEP.get().min(self.max.saturating_sub(from as u64));
        if step > 0 {
            let y = self.up.as_ref().unwrap_or(&self.held);
            self.left = self.read.read_step(XyRuns { x: &self.held, y, heading: &self.held }, into, step)?.left;
            if !grows && self.left == 0 {
                self.read.settle(into)?;
            }
        }
        self.has = into.len() as u64;
        match &self.placed {
            Some(placed) => Ok(placed.add_from(from, path)?),
            None => Ok(()),
        }
    }
}

/// Lets the XY views of every window draw as many samples as `settings` say. The window calls it each frame.
pub fn give_xy_samples_max(ctx: &egui::Context, settings: TimelineSettings) {
    Across::of(ctx).give(settings.xy_samples_max);
}

/// The most samples a view draws, as last given; the default until then.
pub fn samples_max(ctx: &egui::Context) -> XySamplesMax {
    Across::of(ctx).show(ctx, |max: &mut XySamplesMax| *max)
}

impl Placed {
    /// Adds its points from `from` on to `path`, on the session's clock, cut where it is cut.
    fn add_from(&self, from: usize, path: &mut XyPath) -> Result<(), XyError> {
        for (i, &tick) in self.path.ticks().iter().enumerate().skip(from) {
            if self.path.pieces().binary_search(&i).is_ok() {
                path.cut();
            }
            let (Some([x, y]), Some(tick)) = (self.path.point(i), self.place.checked_to_session(Tick(tick))) else {
                continue;
            };
            path.push(tick, x, y, None)?;
        }
        Ok(())
    }
}
