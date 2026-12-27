//! Whether the level of an input is fine, in words, and what was heard of it to say so (REC-3).

use crate::drawn::Drawn;
use crate::meter::Bars;
use crate::parts::LevelControl;
use egui::{Align, Label, Layout, RichText, Ui, vec2};
use std::collections::VecDeque;
use sw_api::sw_api_types::{SessionSpan, SessionTime};
use sw_api::sw_session_api::{ChannelReadingOwned, InputScaleOwned, InputState, SourceInfoOwned, SourceReadingOwned, TakeLayoutOwned};
use sw_settings::{Db, RecordSettings};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::exact_units::Rounding;
use ww_si::units::{Item, Sample};
use ww_si::{Count, Nanos, Secs};

/// Most peaks one channel keeps. Only a peak above all that came after it is kept, so a window takes far fewer.
const PEAKS_MAX: usize = 4_096;

/// Most readings one channel counts items over.
const COUNTED_MAX: usize = 256;

/// The time items a second are counted over: shorter, and a slow bus would jump between nothing and a lot.
const COUNTED_OVER: SessionSpan = Nanos::new(1_000_000_000);

/// The shortest time items a second are told over: a few items of a stream that ended at once are no rate.
const COUNTED_MIN: SessionSpan = Nanos::new(25_000_000);

/// Below this highest peak the input is very quiet, whatever the zone.
const VERY_QUIET: Db = Db::new(-500);

/// The label of the button that forgets the clipped samples.
pub(crate) const CLEAR: &str = "Clear";

/// What [CLEAR] does.
const CLEAR_TIP: &str = "Forgets the samples counted so far. The recording keeps its marks.";

/// How a level is judged.
const JUDGED: &str = "Judged by the highest peak of the last seconds, so it does not flicker. The zone and the time are settings.";

/// How samples at an end of the scale are counted.
const COUNTED: &str = "Counted since the last Clear, or since the recording started.";

/// What was heard of one input since the panel follows it: what its meter and its verdict draw from.
#[derive(Debug, Default)]
pub(crate) struct Heard {
    /// The last reading; `None` before the first.
    last: Option<SourceReadingOwned>,
    /// When it was heard last, and the number of the last recording heard. Both outlast a time without a reading, in
    /// which a recording goes on.
    heard: Option<SessionTime>,
    recording: Option<Count<Item, u32>>,
    /// What each channel gave, in the source's order. It stays while the input is silent, so a count is not lost.
    channels: Vec<Channel>,
    /// Why nothing is heard of it; `None` while it is heard, or where nothing went wrong.
    refused: Option<String>,
    /// The bars as they were drawn last.
    pub(crate) bars: Bars,
}

/// What was heard of one channel.
#[derive(Debug, Default)]
pub(crate) struct Channel {
    peaks: Peaks,
    /// The lowest and the highest value since Clear, in the unit of the scale.
    ends: Option<(f64, f64)>,
    /// The samples at an end of the scale since Clear.
    over: Count<Sample, u64>,
    /// The items of the last readings, each with the time it was read over.
    counted: VecDeque<(SessionSpan, Count<Item, u64>)>,
}

impl Heard {
    /// Takes the next reading. One without channels says that nothing is heard now; what was counted stays.
    pub(crate) fn take(&mut self, reading: SourceReadingOwned) {
        if !reading.channels.is_empty() {
            let is_other = self.channels.len() != reading.channels.len();
            // The session's clock starts again with another project.
            let is_earlier = self.heard.is_some_and(|heard| reading.at < heard);
            if is_other || is_earlier {
                self.channels = reading.channels.iter().map(|_| Channel::default()).collect();
            }
            let recording = reading.recording.map(|recording| recording.number);
            if recording.is_some() && recording != self.recording {
                self.channels.iter_mut().for_each(Channel::forget_over);
                self.recording = recording;
            }
            self.heard = Some(reading.at);
            for (channel, given) in self.channels.iter_mut().zip(reading.channels.iter()) {
                channel.take(given, reading.at, reading.over);
            }
        }
        self.last = Some(reading);
    }

    /// The last reading.
    pub(crate) fn last(&self) -> Option<&SourceReadingOwned> {
        self.last.as_ref()
    }

    /// Takes why nothing is heard of the input, which its meter tells; `None` once it is heard again.
    pub(crate) fn refuse(&mut self, why: Option<&str>) {
        if self.refused.as_deref() != why {
            self.refused = why.map(str::to_owned);
        }
    }

    /// Why nothing is heard of the input; `None` where nothing went wrong.
    pub(crate) fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    /// Each channel with its last reading; none while nothing is heard.
    pub(crate) fn channels(&self) -> impl Iterator<Item = (&Channel, &ChannelReadingOwned)> {
        let given = self.last.iter().flat_map(|last| last.channels.iter());
        self.channels.iter().zip(given)
    }

    /// The highest value `channel` gave in the last `window`; `None` when it gave none, or only silence.
    pub(crate) fn highest(&self, channel: &Channel, window: SessionSpan) -> Option<f64> {
        channel.peaks.highest(self.last.as_ref()?.at, window)
    }

    /// Forgets the samples over range and every peak but the present one; the recording's own counters stay.
    fn clear(&mut self) {
        for channel in &mut self.channels {
            channel.forget_over();
            channel.peaks.keep_newest();
        }
    }
}

impl Channel {
    fn take(&mut self, given: &ChannelReadingOwned, at: SessionTime, over: SessionSpan) {
        match given {
            ChannelReadingOwned::Level { peak, over: samples, .. } => {
                self.peaks.add(at, peak.map_or(f64::NEG_INFINITY, db));
                self.count_over(*samples);
            }
            ChannelReadingOwned::Value { lowest, highest, over: samples, .. } => {
                let (low, high) = (lowest.to_f64(), highest.to_f64());
                // A channel without a value beside others comes as not a number.
                if low.is_finite() && high.is_finite() {
                    self.peaks.add(at, high);
                    let (lowest, highest) = self.ends.unwrap_or((low, high));
                    self.ends = Some((lowest.min(low), highest.max(high)));
                }
                self.count_over(*samples);
            }
            ChannelReadingOwned::Items { items } => {
                self.counted.push_back((over, *items));
                self.trim_counted();
            }
            ChannelReadingOwned::Unknown(_) => {}
        }
    }

    /// Drops the counts that are older than the time items are counted over.
    fn trim_counted(&mut self) {
        let mut whole: i64 = self.counted.iter().map(|(over, _)| over.get()).fold(0, i64::saturating_add);
        while let Some((oldest, _)) = self.counted.front() {
            let without = whole.saturating_sub(oldest.get());
            if without < COUNTED_OVER.get() && self.counted.len() <= COUNTED_MAX {
                break;
            }
            whole = without;
            self.counted.pop_front();
        }
    }

    fn count_over(&mut self, samples: Count<Sample, u64>) {
        self.over = Count::new(self.over.get().saturating_add(samples.get()));
    }

    fn forget_over(&mut self) {
        self.over = Count::new(0);
        self.ends = None;
    }

    /// The items a second over the last second; `None` before the readings took [COUNTED_MIN].
    pub(crate) fn rate(&self) -> Option<f64> {
        let over = self.counted.iter().map(|(over, _)| over.get()).fold(0, i64::saturating_add);
        let is_known = over >= COUNTED_MIN.get();
        let over: Secs<f64> = SessionSpan::new(over).to_rounded(Rounding::NearestEven)?;
        let items: u64 = self.counted.iter().map(|(_, items)| items.get()).fold(0, u64::saturating_add);
        is_known.then(|| items as f64 / over.get())
    }

    /// The samples beyond `scale` since Clear: at full scale for a sound, at an end of its range for a value. A value
    /// that rests at a zero its range starts from is not beyond it: a current that does not flow.
    pub(crate) fn beyond(&self, scale: Option<&InputScaleOwned>) -> Count<Sample, u64> {
        let is_beyond = match (scale, self.ends) {
            (Some(InputScaleOwned::Range { low, high }), Some((lowest, highest))) => {
                let (low, high) = (low.to_f64(), high.to_f64());
                highest >= high || (low < 0.0 && lowest <= low)
            }
            _ => true,
        };
        if is_beyond { self.over } else { Count::new(0) }
    }
}

/// The peaks of a channel that may still be the highest of a window: each is above all that came after it.
#[derive(Debug, Default)]
struct Peaks(VecDeque<(SessionTime, f64)>);

impl Peaks {
    fn add(&mut self, at: SessionTime, peak: f64) {
        while self.0.back().is_some_and(|(_, before)| *before <= peak) {
            self.0.pop_back();
        }
        if self.0.len() >= PEAKS_MAX {
            self.0.pop_front();
        }
        self.0.push_back((at, peak));
    }

    /// The highest peak of the `window` that ends at `now`; `None` without one, or when it was silence.
    fn highest(&self, now: SessionTime, window: SessionSpan) -> Option<f64> {
        let from = now.raw().saturating_sub(window.get());
        let first = self.0.partition_point(|(at, _)| at.raw() < from);
        self.0.get(first).map(|(_, peak)| *peak).filter(|peak| peak.is_finite())
    }

    fn keep_newest(&mut self) {
        let older = self.0.len().saturating_sub(1);
        self.0.drain(..older);
    }
}

/// `level` in decibels below full scale, as it is drawn.
pub(crate) fn db(level: Db) -> f64 {
    f64::from(level.get()) / 10.0
}

/// How long the number holds a peak.
pub(crate) fn hold(settings: &RecordSettings) -> SessionSpan {
    Nanos::new(i64::from(settings.level_hold.get()).saturating_mul(1_000_000))
}

/// How long a peak counts for the verdict.
fn window(settings: &RecordSettings) -> SessionSpan {
    Nanos::new(i64::from(settings.level_window.get()).saturating_mul(1_000_000_000))
}

/// Whether `layout` leaves out `channel`, counted from 0.
pub(crate) fn is_off(layout: &TakeLayoutOwned, channel: usize) -> bool {
    layout.off.iter().any(|off| usize::from(off.get()) == channel)
}

/// What the line says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Word {
    /// So many samples at full scale.
    Clipped(Count<Sample, u64>),
    /// So many samples of a value at an end of its range.
    AtEnd(Count<Sample, u64>),
    NearlyTooLoud,
    VeryQuiet,
    Quiet,
    Fine,
}

impl Word {
    /// The word for a sound whose highest peak is `top`, `None` for silence, with the loudest sounds wanted in `zone`.
    fn of_sound(top: Option<f64>, clipped: Count<Sample, u64>, zone: (Db, Db)) -> Self {
        let top = top.unwrap_or(f64::NEG_INFINITY);
        if clipped.get() > 0 {
            Self::Clipped(clipped)
        } else if top > db(zone.1) {
            Self::NearlyTooLoud
        } else if top >= db(zone.0) {
            Self::Fine
        } else if top < db(VERY_QUIET) {
            Self::VeryQuiet
        } else {
            Self::Quiet
        }
    }

    fn tone(self) -> Tone {
        match self {
            Self::Clipped(_) | Self::AtEnd(_) => Tone::Crit,
            Self::NearlyTooLoud | Self::VeryQuiet => Tone::Warn,
            Self::Quiet | Self::Fine => Tone::Good,
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Clipped(_) => "Too loud",
            Self::AtEnd(_) => "At the end of its range",
            Self::NearlyTooLoud => "Nearly too loud",
            Self::VeryQuiet => "Very quiet",
            Self::Quiet => "Quiet",
            Self::Fine => "Level is fine",
        }
    }

    /// Whether there are samples for [CLEAR] to forget.
    fn has_count(self) -> bool {
        matches!(self, Self::Clipped(_) | Self::AtEnd(_))
    }

    /// How it is judged.
    fn judged(self) -> &'static str {
        if self.has_count() { COUNTED } else { JUDGED }
    }

    /// What to do about it, with the `control` that sets the level; the gain stays as it is while the input
    /// `is_recording`.
    fn advice(self, control: LevelControl, is_recording: bool) -> String {
        let (down, up) = match control {
            LevelControl::Gain if is_recording => (
                "turn the gain in Set up down for the next recording",
                "turn the gain in Set up up for the next recording",
            ),
            LevelControl::Gain => ("turn the gain in Set up down", "turn the gain in Set up up"),
            LevelControl::Knob => ("turn the device's knob down, gain at 0 dB", "turn the device's knob up, gain at 0 dB"),
            LevelControl::Unknown => ("turn it down", "turn it up"),
        };
        match self {
            Self::Clipped(samples) => format!("{} clipped, {down}", counted(samples)),
            Self::AtEnd(samples) => format!("{}, the true value may lie beyond", counted(samples)),
            Self::NearlyTooLoud => format!("{down}, a little"),
            Self::VeryQuiet => format!("{up}, or check the plug"),
            Self::Quiet => "fine for loud sounds to come".to_owned(),
            Self::Fine => "peaks reach the marked zone".to_owned(),
        }
    }
}

/// `samples` with its noun.
fn counted(samples: Count<Sample, u64>) -> String {
    match samples.get() {
        1 => "1 sample".to_owned(),
        samples => format!("{samples} samples"),
    }
}

/// What to say of `heard`, by the channels that `source` records; `None` for nothing to say.
fn judge(heard: &Heard, source: &SourceInfoOwned, scale: Option<&InputScaleOwned>, settings: &RecordSettings) -> Option<Word> {
    if !matches!(heard.last()?.state, InputState::Listening | InputState::Recording) {
        return None;
    }
    let layout = source.takes.as_ref().map(|takes| &takes.layout);
    let is_on = |at: usize| layout.is_none_or(|layout| !is_off(layout, at));
    let on: Vec<_> = heard.channels().enumerate().filter(|(at, _)| is_on(*at)).map(|(_, channel)| channel).collect();
    let beyond = on.iter().map(|(channel, _)| channel.beyond(scale).get()).fold(0, u64::saturating_add);
    let beyond = Count::new(beyond);
    match on.first()?.1 {
        ChannelReadingOwned::Level { .. } => {
            let tops = on.iter().filter_map(|(channel, _)| heard.highest(channel, window(settings)));
            Some(Word::of_sound(tops.reduce(f64::max), beyond, settings.level_zone()))
        }
        ChannelReadingOwned::Value { .. } => (beyond.get() > 0).then_some(Word::AtEnd(beyond)),
        ChannelReadingOwned::Items { .. } | ChannelReadingOwned::Unknown(_) => None,
    }
}

/// Draws the line under the level of `source`; it keeps its height when it is empty, as it is while the input
/// has no level (`has_level`).
pub(crate) fn verdict(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned, has_level: bool) {
    let scale = drawn.shown.input(&source.source).map(|input| &input.scale);
    let control = drawn.parts.of(source).map_or(LevelControl::Unknown, |part| part.level_control(source));
    let is_recording = drawn.off(source).is_some();
    let heard = drawn.view.heard.get_mut(&crate::Key::of(&source.source));
    let height = ui.spacing().interact_size.y.max(ui.tokens().type_scale.body.line_height);
    let size = vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(size);
        let Some(heard) = heard.filter(|_| has_level) else { return };
        let Some(word) = judge(heard, source, scale, &drawn.settings) else {
            return;
        };
        if line(ui, word, &word.advice(control, is_recording)) {
            heard.clear();
        }
    });
}

/// Draws `word` and its `advice`; whether Clear was clicked.
fn line(ui: &mut Ui, word: Word, advice: &str) -> bool {
    let judged = word.judged();
    ui.badge(word.text(), word.tone(), judged);
    // From the right, so a long advice is cut and Clear is not.
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let is_cleared = word.has_count() && ui.add(ActionButton::new(CLEAR, CLEAR_TIP)).clicked();
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let ink = ui.tokens().colors.text_muted;
            let shown = ui.add(Label::new(RichText::new(advice).color(ink)).truncate());
            Tip::new(word.text()).text(format!("{advice}.\n{judged}")).show(shown);
        });
        is_cleared
    })
    .inner
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sw_api::sw_session_api::InputRecording;
    use ww_api::prelude::MaxLen;
    use ww_si::ww_numeric::NumericValue;
    use ww_si::{AnyQuantityOwned, Prefix, SIExprOwned, Unit as _, UnitExpr};

    const ZONE: (Db, Db) = (Db::new(-240), Db::new(-60));

    pub(crate) fn at(seconds: i64) -> SessionTime {
        SessionTime::new(Nanos::new(seconds * 1_000_000_000))
    }

    fn seconds(seconds: i64) -> SessionSpan {
        Nanos::new(seconds * 1_000_000_000)
    }

    fn sound(peak: Option<i16>, over: u64) -> ChannelReadingOwned {
        let peak = peak.map(Db::new);
        ChannelReadingOwned::Level { peak, average: peak, held: peak, over: Count::new(over) }
    }

    /// A channel whose every value is `value` in `unit`.
    pub(crate) fn steady(value: f64, unit: &'static UnitExpr) -> ChannelReadingOwned {
        let quantity = || AnyQuantityOwned {
            prefix: Prefix::Unit,
            value: NumericValue::F64(value),
            unit: SIExprOwned::from(unit),
        };
        ChannelReadingOwned::Value {
            lowest: quantity(),
            highest: quantity(),
            average: quantity(),
            held: quantity(),
            over: Count::new(0),
        }
    }

    #[test]
    fn a_few_items_of_a_stream_that_ended_at_once_are_no_rate() {
        let mut channel = Channel::default();
        let items = ChannelReadingOwned::Items { items: Count::new(3) };
        channel.take(&items, at(1), Nanos::new(300_000));
        assert_eq!(channel.rate(), None, "3 items in 0.3 ms are not 10 000 a second");
        channel.take(&items, at(2), seconds(1));
        assert_eq!(channel.rate(), Some(3.0));
    }

    /// A reading of `channels` over the second up to `at`, while the recording `number` runs.
    pub(crate) fn reading(at: SessionTime, channels: Vec<ChannelReadingOwned>, number: Option<u32>) -> SourceReadingOwned {
        let recording = number.map(|number| InputRecording {
            number: Count::new(number),
            since: SessionTime::new(Nanos::new(0)),
            length: Nanos::new(0),
            stored: Count::new(0),
            gaps: Count::new(0),
            lost: Nanos::new(0),
            last_gap: None,
            is_split: false,
        });
        SourceReadingOwned {
            source: sw_record_testkit::source("audio0", "samples"),
            state: InputState::Listening,
            at,
            over: seconds(1),
            channels: MaxLen::new(channels).expect("few channels"),
            recording,
        }
    }

    fn word(top: Option<f64>, clipped: u64) -> Word {
        Word::of_sound(top, Count::new(clipped), ZONE)
    }

    #[test]
    fn each_zone_has_its_word() {
        assert_eq!(word(Some(-3.0), 37), Word::Clipped(Count::new(37)));
        assert_eq!(word(Some(-5.9), 0), Word::NearlyTooLoud);
        assert_eq!(word(Some(-6.0), 0), Word::Fine);
        assert_eq!(word(Some(-24.0), 0), Word::Fine);
        assert_eq!(word(Some(-24.1), 0), Word::Quiet);
        assert_eq!(word(Some(-50.0), 0), Word::Quiet);
        assert_eq!(word(Some(-50.1), 0), Word::VeryQuiet);
        assert_eq!(word(None, 0), Word::VeryQuiet, "every sample was zero");
    }

    #[test]
    fn the_advice_names_the_control() {
        let clipped = Word::Clipped(Count::new(37));
        let advice = |control| clipped.advice(control, false);
        assert_eq!(advice(LevelControl::Gain), "37 samples clipped, turn the gain in Set up down");
        assert_eq!(advice(LevelControl::Knob), "37 samples clipped, turn the device's knob down, gain at 0 dB");
        assert_eq!(advice(LevelControl::Unknown), "37 samples clipped, turn it down");
        assert_eq!(Word::Clipped(Count::new(1)).advice(LevelControl::Unknown, false), "1 sample clipped, turn it down");
    }

    #[test]
    fn a_gain_that_is_off_while_recording_is_for_the_next_one() {
        let clipped = Word::Clipped(Count::new(37));
        let advice = clipped.advice(LevelControl::Gain, true);
        assert_eq!(advice, "37 samples clipped, turn the gain in Set up down for the next recording");
        let knob = |is_recording| clipped.advice(LevelControl::Knob, is_recording);
        assert_eq!(knob(true), knob(false), "a knob turns at any time");
    }

    #[test]
    fn a_count_says_it_runs_since_clear() {
        assert_eq!(Word::Clipped(Count::new(37)).judged(), COUNTED);
        assert_eq!(Word::NearlyTooLoud.judged(), JUDGED);
    }

    #[test]
    fn a_count_outlasts_a_time_without_a_reading_and_goes_with_the_next_recording() {
        let mut heard = Heard::default();
        let count = |heard: &Heard| heard.channels[0].beyond(None).get();
        heard.take(reading(at(5), vec![sound(Some(0), 37)], Some(1)));
        heard.take(reading(at(0), Vec::new(), None));
        heard.take(reading(at(8), vec![sound(Some(0), 3)], Some(1)));
        assert_eq!(count(&heard), 40, "the same recording went on");
        heard.take(reading(at(9), vec![sound(Some(0), 2)], None));
        assert_eq!(count(&heard), 42, "its end forgets nothing");
        heard.take(reading(at(10), vec![sound(Some(0), 1)], Some(2)));
        assert_eq!(count(&heard), 1, "the next recording starts at zero");
    }

    #[test]
    fn a_channel_without_a_value_leaves_the_peaks_alone() {
        let mut channel = Channel::default();
        for (second, value) in [5.0, f64::NAN, 2.0].into_iter().enumerate() {
            let now = at(i64::try_from(second).expect("few seconds"));
            channel.take(&steady(value, Item::EXPR), now, seconds(1));
        }
        assert_eq!(channel.peaks.highest(at(2), seconds(9)), Some(5.0));
        assert_eq!(channel.peaks.highest(at(2), seconds(1)), Some(2.0));
        assert_eq!(channel.ends, Some((2.0, 5.0)));
    }

    #[test]
    fn the_highest_peak_counts_until_its_window_is_over() {
        let mut peaks = Peaks::default();
        peaks.add(at(0), -3.0);
        peaks.add(at(1), -20.0);
        peaks.add(at(2), -40.0);
        assert_eq!(peaks.highest(at(3), seconds(3)), Some(-3.0));
        assert_eq!(peaks.highest(at(4), seconds(3)), Some(-20.0));
        assert_eq!(peaks.highest(at(9), seconds(3)), None);
        peaks.add(at(10), -10.0);
        assert_eq!(peaks.0.len(), 2, "a peak below a later one never counts again");
    }

    #[test]
    fn clear_forgets_the_count_and_every_peak_but_the_present_one() {
        let mut channel = Channel::default();
        channel.take(&sound(Some(0), 30), at(0), seconds(1));
        channel.take(&sound(Some(-200), 7), at(1), seconds(1));
        assert_eq!(channel.beyond(None), Count::new(37));

        let mut heard = Heard { channels: vec![channel], ..Heard::default() };
        heard.clear();
        let channel = &heard.channels[0];
        assert_eq!(channel.beyond(None), Count::new(0));
        assert_eq!(channel.peaks.highest(at(1), seconds(30)), Some(-20.0));
    }

    #[test]
    fn items_are_counted_over_a_second() {
        let mut channel = Channel::default();
        assert_eq!(channel.rate(), None);
        for tenth in 0..30 {
            let items = Count::new(if tenth < 20 { 100 } else { 5 });
            channel.take(&ChannelReadingOwned::Items { items }, at(tenth), Nanos::new(100_000_000));
        }
        assert_eq!(channel.rate(), Some(50.0));
        assert_eq!(channel.counted.len(), 10);
    }
}
