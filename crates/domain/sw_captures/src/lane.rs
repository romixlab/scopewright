//! Where digital channels go: a lane of all of them, and a mark that names them, as a capture of a device puts them.
//!
//! This is the only module that writes digital channels. Once a reader can write a signal bank, it is the one to change.

use crate::curve::series;
use crate::recording::CLOCK;
use core::num::NonZeroU16;
use eventfull_reader_module::api::{Amount, FoundTrackOwned};
use eventfull_reader_module::{EventItems, Recording, Result as ReadResult, failed};
use sw_capture::{EventsTrack, Tick};
use sw_items::ITEMS;
use sw_items::logic::{
    ANALYZER_DIMENSION, LOGIC_LINES_MAX, LOGIC_MARK_LABEL, LOGIC_MARK_PATH, LOGIC_NAME_MAX, LogicLineOwned, LogicMarkOwned, LogicTakeOwned,
    LogicWayOwned, LogicWhatOwned,
};
use sw_items::tape::FILE_DIMENSION;
use sw_logic::lane_label;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::exact_units::Ratio64;
use ww_si::units::{Channel, Sample};
use ww_si::{Count, Hertz, Index, Nanos};
use ww_tape::{Element, TrackNum, TrackRepeat};

/// Most channels of a lane: a channel is numbered by a byte.
pub const CHANNELS_MAX: Count<Channel, u32> = Count::new(256);
/// The analyzer of a lane, as that of a device is called, so that the lane has its names and its menus.
const ANALYZER: &str = "logic";
/// The number of the lane.
const LANE: TrackNum = TrackNum::new(1);
/// The number of the track of marks.
const MARKS: TrackNum = TrackNum::new(2);

/// One digital channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Its number on the analyzer, from 0.
    pub number: Index<Channel, u8>,
    /// Its name.
    pub name: String,
}

/// The digital channels of a file, which are sampled together.
#[derive(Debug, Clone, PartialEq)]
pub struct Lane {
    /// The channels, in the order of the values of a sample.
    pub lines: Vec<Line>,
    /// The samples a second.
    pub rate: Ratio64,
    /// The nanoseconds from one sample to the next.
    pub period: Ratio64,
    /// The samples of the file.
    pub samples: Count<Sample, u64>,
}

impl Lane {
    /// The label of its track.
    pub(crate) fn label(&self) -> String {
        let numbers: Vec<_> = self.lines.iter().map(|line| line.number).collect();
        lane_label(ANALYZER, &numbers)
    }

    /// Whether a mark holds the names of all its channels.
    fn is_named(&self) -> bool {
        self.lines.len() <= LOGIC_LINES_MAX
    }

    /// Its tracks, in the file `file_name`.
    ///
    /// # Errors
    ///
    /// It has no channel, or too many.
    pub(crate) fn tracks(&self, file_name: &str) -> ReadResult<Vec<FoundTrackOwned>> {
        let channels = u16::try_from(self.lines.len()).ok().and_then(NonZeroU16::new);
        let channels = channels.ok_or_else(|| failed("The digital channels are none or too many."))?;
        let def = series((LANE, &self.label()), file_name, (channels, Element::Bool), self.period);
        let amount = Some(Amount::Stated(self.samples.get()));
        let mut tracks = vec![FoundTrackOwned { def, amount }];
        if self.is_named() {
            let marks = EventsTrack {
                label: LOGIC_MARK_LABEL,
                dimensions: &[(ANALYZER_DIMENSION, ANALYZER), (FILE_DIMENSION, file_name)],
                item_crate: ITEMS.version,
                item_path: LOGIC_MARK_PATH,
                item_wire: ITEMS.wire,
                spans: true,
            };
            let def = marks.def((MARKS.get(), CLOCK.get()), TrackRepeat::Stream, ITEMS.hash);
            tracks.push(FoundTrackOwned { def, amount: None });
        }
        Ok(tracks)
    }

    /// Whether its samples are wanted.
    pub(crate) fn is_wanted(out: &Recording<'_>) -> bool {
        out.wants(LANE)
    }

    /// Writes `levels`, whole samples of all channels.
    pub(crate) async fn push(out: &mut Recording<'_>, levels: &[bool]) -> ReadResult<()> {
        out.samples(LANE, levels).await
    }

    /// Says that the next `samples` are lost.
    pub(crate) async fn lose(out: &mut Recording<'_>, samples: Count<Sample, u64>) -> ReadResult<()> {
        if samples.get() == 0 {
            return Ok(());
        }
        out.gap(LANE, samples.get()).await
    }

    /// Says that the next sample is at `at`.
    pub(crate) async fn start(out: &mut Recording<'_>, at: Tick) -> ReadResult<()> {
        out.start_samples(LANE, at).await
    }

    /// Writes the mark that names the channels, over `start..end`.
    pub(crate) async fn mark(&self, out: &mut Recording<'_>, (start, end): (Tick, Tick)) -> ReadResult<()> {
        if !self.is_named() {
            return Ok(());
        }
        let unfit = |error: &dyn core::fmt::Debug| failed(format!("The names of the channels cannot be written: {error:?}."));
        let lines = self.lines.iter().map(|line| {
            let name = MaxLen::new(cut(&line.name).to_owned()).map_err(|error| unfit(&error))?;
            Ok(LogicLineOwned { channel: line.number, name })
        });
        let lines = lines.collect::<ReadResult<Vec<_>>>()?;
        let rate = hertz(self.rate);
        let take = LogicTakeOwned {
            way: LogicWayOwned::Stream,
            lines: MaxLen::new(lines).map_err(|error| unfit(&error))?,
            rate_asked: rate,
            rate,
            threshold: None,
            samples: self.samples,
            ended: None,
        };
        let mark = LogicMarkOwned {
            start: Nanos::new(start.0),
            end: Nanos::new(end.0),
            what: LogicWhatOwned::Taken(take),
        };
        let payload = mark.to_ww_bytes_owned().map_err(|error| unfit(&error))?;
        let items = EventItems {
            starts: vec![start.0],
            ends: vec![end.0],
            flags: vec![0],
            lengths: vec![u32::try_from(payload.len()).map_err(failed)?],
            payload,
            ..EventItems::default()
        };
        out.item_columns(MARKS, items).await
    }

    /// What of the names a lane cannot show, in sentences.
    pub(crate) fn told(&self) -> Vec<String> {
        let name = |line: &Line| format!("{} {}", line.number.get(), line.name);
        if !self.is_named() {
            let names: Vec<String> = self.lines.iter().map(name).collect();
            return vec![format!(
                "The lane shows the numbers of its {} channels, as it has names for at most {LOGIC_LINES_MAX}. They are: {}.",
                self.lines.len(),
                names.join(", ")
            )];
        }
        let long = self.lines.iter().filter(|line| cut(&line.name).len() < line.name.len()).map(name);
        let long: Vec<String> = long.collect();
        let told = (!long.is_empty()).then(|| format!("Names cut to {LOGIC_NAME_MAX} bytes: {}.", long.join(", ")));
        told.into_iter().collect()
    }
}

/// As much of `name` as a mark holds.
fn cut(name: &str) -> &str {
    let end = (0..=LOGIC_NAME_MAX).rev().find(|end| name.is_char_boundary(*end));
    name.get(..end.unwrap_or(0)).unwrap_or(name)
}

/// `rate` as a quantity: exact where it is a whole number of hertz or megahertz.
fn hertz(rate: Ratio64) -> Hertz {
    const MEGA: u64 = 1_000_000;
    let (num, den) = rate.parts();
    if den == 1 {
        if let Ok(whole) = u32::try_from(num) {
            return Hertz::base(whole);
        }
        if let (0, Ok(mega)) = (num % MEGA, u32::try_from(num / MEGA)) {
            return Hertz::mega(mega);
        }
    }
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "a rate to be read, to seven digits"
    )]
    let near = (num as f64 / den as f64) as f32;
    Hertz::base(near)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_cut_between_letters() {
        assert_eq!(cut("SDA"), "SDA");
        assert_eq!(cut(&"x".repeat(40)), "x".repeat(32));
        let wide = format!("x{}", "\u{e9}".repeat(20));
        assert_eq!(cut(&wide).len(), 31, "the letter at the limit has two bytes");
    }

    #[test]
    fn a_rate_is_told_exactly_where_it_can_be() {
        let of = |num, den| hertz(Ratio64::new(num, den).expect("a ratio"));
        assert_eq!(of(24_000_000, 1), Hertz::base(24_000_000_u32));
        assert_eq!(of(6_250_000_000, 1), Hertz::mega(6_250_u32));
        assert_eq!(of(25, 2), Hertz::base(12.5_f32));
    }
}
