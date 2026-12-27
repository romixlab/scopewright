//! The averages of a quantity's channels as small lanes (REC-25, TL-379): what the panel hears goes to the project's live
//! values, and the set-up of an input shows a lane for each of its channels.
//!
//! A reading tells no single samples. It has the lowest, the highest and the average since the reading before, so a lane
//! draws the averages and says so. A short peak stays on the bar of the level.

use crate::drawn::Drawn;
use crate::follow::EVERY;
use crate::meter;
use crate::model::Key;
use egui::{Ui, vec2};
use std::collections::{BTreeMap, BTreeSet};
use sw_api::sw_session_api::{ChannelReadingOwned, InputScaleOwned, SourceInfoOwned, SourceReadingOwned};
use sw_capture::{SessionClock, Tick};
use sw_lane_ui::PanelLane;
use sw_live::{Feeder, Live, LiveItem, OwnValue};
use sw_panels::LaneHost;
use ve_basics::FoldRest;
use ve_theme::{Tip, UiExt as _};

/// Most lanes of one input in view at once; the others stand under a fold.
const UNFOLDED_MAX: usize = 4;

/// The height of a lane, in points.
const HEIGHT: f32 = 40.0;

/// The fold of the lanes past [UNFOLDED_MAX].
const MORE: &str = "More channels";

/// The lanes of the panel, and its hand on the live values.
#[derive(Default)]
pub(crate) struct Lanes {
    /// What the lanes are drawn on; `None` where the app gave nothing, and then no input has one.
    host: Option<LaneHost>,
    /// The clock of the session the values below went to.
    clock: Option<SessionClock>,
    /// One for each role, by it.
    feeders: BTreeMap<String, Feeder>,
    /// The channels of each input whose values are quantities.
    inputs: BTreeMap<Key, Vec<Channel>>,
    /// Why no value can be kept.
    refused: Option<String>,
}

impl core::fmt::Debug for Lanes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Lanes")
            .field("inputs", &self.inputs)
            .field("refused", &self.refused)
            .finish_non_exhaustive()
    }
}

/// A channel among the live values.
#[derive(Debug)]
struct Channel {
    item: LiveItem,
    /// The end of the last reading that had a value; `None` before the first and since a gap began.
    heard: Option<Tick>,
}

impl Channel {
    /// The channel `at`, counted from 0, of the input `key`.
    // spirit-level: allow(exact-units-plain-number) a place in a slice, written into a name only
    fn new(key: &Key, at: usize) -> Self {
        let item = LiveItem { role: key.role.clone(), name: format!("{}#{at}", key.path) };
        Self { item, heard: None }
    }

    /// Gives `feeder` the average of the reading `given`, which ended at `at`. A channel without a value beside others
    /// comes as not a number: that is a gap.
    fn take(&mut self, feeder: &mut Feeder, given: &ChannelReadingOwned, at: Tick) {
        match given {
            ChannelReadingOwned::Value { average, .. } if average.to_f64().is_finite() => {
                feeder.put(&self.item.name, OwnValue::Reading(Box::new(average.clone())), at);
                self.heard = Some(at);
            }
            _ => self.miss(feeder),
        }
    }

    /// Begins a gap right after the last value. The time of the reading that tells it is not used: one of a stream that
    /// closed has none.
    fn miss(&mut self, feeder: &mut Feeder) {
        if let Some(Tick(heard)) = self.heard.take() {
            feeder.miss(&self.item.name, Tick(heard.saturating_add(1)));
        }
    }
}

/// Makes `channels` at least `count` channels of the input `key`.
// spirit-level: allow(exact-units-plain-number) the length of a list
fn grow(channels: &mut Vec<Channel>, key: &Key, count: usize) {
    for at in channels.len()..count {
        channels.push(Channel::new(key, at));
    }
}

impl Lanes {
    /// Lanes drawn on `host`, their values given to the live values of its project.
    pub(crate) fn on(host: LaneHost) -> Self {
        Self { host: Some(host), ..Self::default() }
    }

    /// Gives the averages of `reading` to the live values. One without channels leaves a gap: its input is held, waits or
    /// is not connected. Levels of a sound and counts of items are no quantities.
    pub(crate) fn take(&mut self, reading: &SourceReadingOwned) {
        let key = Key::of(&reading.source);
        let given = &reading.channels;
        if given.is_empty() {
            self.miss(&key);
            return;
        }
        if !given.iter().any(|channel| matches!(channel, ChannelReadingOwned::Value { .. })) {
            return;
        }
        let Some(live) = self.live() else { return };
        let feeder = self.feeders.entry(key.role.clone()).or_insert_with(|| live.follow(&key.role, EVERY));
        let channels = self.inputs.entry(key.clone()).or_default();
        grow(channels, &key, given.len());
        let at = Tick(reading.at.raw());
        for (channel, given) in channels.iter_mut().zip(given.iter()) {
            channel.take(feeder, given, at);
        }
        channels.iter_mut().skip(given.len()).for_each(|channel| channel.miss(feeder));
    }

    /// Goes on with the inputs of `followed` alone: the values of every other one end in a gap, and a role without an input
    /// leaves its tracks to the next panel that has values for them.
    pub(crate) fn keep(&mut self, followed: &BTreeSet<Key>) {
        let Self { feeders, inputs, .. } = self;
        inputs.retain(|key, channels| {
            let stays = followed.contains(key);
            if let Some(feeder) = feeders.get_mut(&key.role).filter(|_| !stays) {
                channels.iter_mut().for_each(|channel| channel.miss(feeder));
            }
            stays
        });
        feeders.retain(|role, _| inputs.keys().any(|key| key.role == *role));
    }

    /// Begins a gap in every channel of the input `key`.
    fn miss(&mut self, key: &Key) {
        if let (Some(feeder), Some(channels)) = (self.feeders.get_mut(&key.role), self.inputs.get_mut(key)) {
            channels.iter_mut().for_each(|channel| channel.miss(feeder));
        }
    }

    /// The live values of the project shown now; `None` without a host, and where they cannot be kept. Those of another
    /// project start anew.
    fn live(&mut self) -> Option<Live> {
        match self.host.as_ref()?.commands().live() {
            Ok(live) => {
                let clock = Some(live.captures().session());
                if self.clock != clock {
                    self.feeders.clear();
                    self.inputs.clear();
                    self.clock = clock;
                }
                self.refused = None;
                Some(live)
            }
            Err(error) => {
                self.refused = Some(error.to_string());
                None
            }
        }
    }

    /// Draws a lane for each channel of the input `key`, called `name`: at least `told` ones, as many as it told it has.
    // spirit-level: allow(exact-units-plain-number) how many channels a list has at least
    fn show(&mut self, ui: &mut Ui, (key, name): (&Key, &str), told: usize) {
        let Self { host: Some(host), inputs, refused, .. } = self else {
            return;
        };
        if told == 0 && !inputs.contains_key(key) {
            return;
        }
        let channels = inputs.entry(key.clone()).or_default();
        grow(channels, key, told);
        let about = about();
        let drawing = Drawing {
            host,
            name,
            channels: channels.len(),
            about: &about,
            refused: refused.as_deref(),
        };
        let (first, rest) = channels.split_at(channels.len().min(UNFOLDED_MAX));
        ui.push_id("record.lanes", |ui| {
            for (at, channel) in first.iter().enumerate() {
                drawing.lane(ui, at, &channel.item);
            }
            if rest.is_empty() {
                return;
            }
            let mut fold = FoldRest::new(ui, "record.lanes.more");
            let header = fold.header(ui, format!("{MORE} ({})", rest.len()));
            Tip::new(MORE).text("A lane for each of the other channels of this input.").show(header);
            if fold.is_open() {
                for (at, channel) in rest.iter().enumerate() {
                    drawing.lane(ui, first.len() + at, &channel.item);
                }
            }
        });
    }
}

/// What all lanes of an input have in common.
struct Drawing<'a> {
    host: &'a LaneHost,
    /// The input's name.
    name: &'a str,
    /// How many channels it has.
    // spirit-level: allow(exact-units-plain-number) the length of a list
    channels: usize,
    /// What a lane draws, said on its caption and in the card at the pointer.
    about: &'a str,
    refused: Option<&'a str>,
}

impl Drawing<'_> {
    /// Draws what the lane shows in a word, then the lane of the channel `at`, counted from 0, whose values are `item`.
    // spirit-level: allow(exact-units-plain-number) a place in a list, written into a name only
    fn lane(&self, ui: &mut Ui, at: usize, item: &LiveItem) {
        let (words, name) = if self.channels == 1 {
            ("Average".to_owned(), format!("Average of {}", self.name))
        } else {
            let channel = at + 1;
            (format!("Average, channel {channel}"), format!("Average of {}, channel {channel}", self.name))
        };
        let caption = ui.muted_label(words);
        Tip::new(name.as_str()).text(self.about).show(caption);
        let size = vec2(ui.available_width(), HEIGHT);
        PanelLane::new(&name, item).size(size).about(self.about).refused(self.refused).show(ui, self.host);
    }
}

/// What a lane draws, over which time.
fn about() -> String {
    format!(
        "Each value is the average since the reading before it, about {} ms. A shorter peak shows on the bar of the level.",
        EVERY.get()
    )
}

/// Draws a lane for each channel of `source`, where its values are quantities.
pub(crate) fn lanes(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) {
    let scale = drawn.shown.input(&source.source).map(|info| &info.scale);
    let is_quantity = matches!(scale, Some(InputScaleOwned::Open | InputScaleOwned::Range { .. }));
    let told = if is_quantity { meter::channels(source) } else { 0 };
    drawn.view.lanes.show(ui, (&Key::of(&source.source), source.name.as_str()), told);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verdict::tests::{at, reading, steady};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    use sw_api::sw_session_api::InputState;
    use sw_capture::TickSpan;
    use sw_panels::{Home, LaneLooks};
    use sw_record_testkit::{Bench, SOUND};
    use ww_si::Unit as _;
    use ww_si::units::{Ampere, Volt};

    /// The input the readings of these tests are of.
    fn input() -> Key {
        Key { role: SOUND.to_owned(), path: "samples".to_owned() }
    }

    fn lanes_of(bench: &Bench) -> Lanes {
        Lanes::on(LaneHost::new(bench.commands.clone(), Home::default(), LaneLooks::default()))
    }

    /// The gaps of the channel `channel`; `None` while it has no track.
    fn gaps(bench: &Bench, channel: usize) -> Option<Vec<TickSpan>> {
        let live = bench.commands.live().expect("live values are kept");
        let track = live.track(&Channel::new(&input(), channel).item)?;
        let run = track.run.expect("a live track names its run");
        Some(live.captures().store().gaps(run, track.track))
    }

    /// The tick `seconds` after the session's start.
    fn tick(seconds: i64) -> Tick {
        Tick(at(seconds).raw())
    }

    #[test]
    fn a_held_input_leaves_a_gap_from_its_last_value_on() {
        let bench = Bench::new();
        let mut lanes = lanes_of(&bench);
        let current = || vec![steady(0.12, Ampere::EXPR)];
        lanes.take(&reading(at(1), current(), None));
        lanes.take(&SourceReadingOwned { state: InputState::Held, ..reading(at(2), Vec::new(), None) });
        // the reading of a stream that closed has no time
        lanes.take(&SourceReadingOwned { state: InputState::Closed, ..reading(at(0), Vec::new(), None) });
        lanes.take(&reading(at(4), current(), None));

        let gaps = gaps(&bench, 0).expect("the current has a track");
        let [gap] = gaps.as_slice() else {
            panic!("one gap: {gaps:?}");
        };
        assert_eq!(gap.start(), Tick(tick(1).0 + 1), "nothing is known right after the last value");
        assert!(gap.end() > tick(3), "it lasts until the next value: {gap:?}");
    }

    #[test]
    fn a_channel_without_a_value_has_a_gap_and_the_other_has_none() {
        let bench = Bench::new();
        let mut lanes = lanes_of(&bench);
        for (second, volts) in [(1, 3.3), (2, f64::NAN), (3, 3.3)] {
            lanes.take(&reading(at(second), vec![steady(volts, Volt::EXPR), steady(0.12, Ampere::EXPR)], None));
        }
        assert_eq!(gaps(&bench, 0).map(|gaps| gaps.len()), Some(1), "not a number is no value");
        assert_eq!(gaps(&bench, 1).map(|gaps| gaps.len()), Some(0));
    }

    #[test]
    fn an_input_that_is_not_followed_any_more_ends_in_a_gap() {
        let bench = Bench::new();
        let mut lanes = lanes_of(&bench);
        let current = || vec![steady(0.12, Ampere::EXPR)];
        lanes.take(&reading(at(1), current(), None));
        lanes.keep(&BTreeSet::from([input()]));
        lanes.take(&reading(at(2), current(), None));
        assert_eq!(gaps(&bench, 0).map(|gaps| gaps.len()), Some(0), "it was followed all the time");

        lanes.keep(&BTreeSet::new());
        lanes.take(&reading(at(5), current(), None));
        assert_eq!(gaps(&bench, 0).map(|gaps| gaps.len()), Some(1), "the panel was hidden");
    }

    #[test]
    fn a_sound_is_no_quantity() {
        let bench = Bench::new();
        let mut lanes = lanes_of(&bench);
        let level = ChannelReadingOwned::Level {
            peak: None,
            average: None,
            held: None,
            over: ww_si::Count::new(0),
        };
        lanes.take(&reading(at(1), vec![level], None));
        assert!(lanes.inputs.is_empty());
        assert_eq!(gaps(&bench, 0), None, "it has no track");
    }

    #[test]
    fn eight_channels_fold_and_open() {
        let bench = Bench::new();
        let mut lanes = lanes_of(&bench);
        lanes.take(&reading(at(1), vec![steady(3.3, Volt::EXPR); 8], None));
        let draw = |ui: &mut Ui, lanes: &mut Lanes| {
            ve_theme::setup(ui.ctx());
            lanes.show(ui, (&input(), "adc"), 0);
        };
        let mut h = Harness::builder().with_size(vec2(344.0, 900.0)).wgpu().build_ui_state(draw, lanes);
        h.run_steps(3);
        let shown = |h: &Harness<'_, Lanes>| {
            let has = |channel: &usize| h.query_by_label(&format!("Average of adc, channel {channel}")).is_some();
            (1..=8).filter(has).count()
        };
        assert_eq!(shown(&h), UNFOLDED_MAX);

        h.get_by_label("More channels (4)").click_accesskit();
        h.run_steps(3);
        assert_eq!(shown(&h), 8, "each has its lane");
    }

    #[test]
    fn a_lane_says_that_it_draws_averages_and_over_which_time() {
        assert!(about().contains("average since the reading before it, about 50 ms"), "{}", about());
    }
}
