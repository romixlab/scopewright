//! What the person chose for the next capture, as the tab keeps it, and the settings it makes for a command.

use exact_units::{Fixed, prefix, units as unit};
use serde::{Deserialize, Serialize};
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{
    CaptureConfigOwned, ChannelCondition, Condition, Encoding, LaCapabilitiesOwned, StreamConfigOwned, TriggerOwned, TriggerStageOwned,
};
use ww_si::units::{Channel, Sample};
use ww_si::{Count, Hertz, Hz, Index, Volt};

use crate::words::whole_rate;

/// The samples a new draft asks for.
const SAMPLES_FIRST: Count<Sample, u32> = Count::new(10_000);

/// A threshold in whole millivolts.
pub(crate) type Threshold = Fixed<unit::Volt, prefix::Milli, i32>;

/// What a channel has to do for the trigger.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum When {
    /// The trigger does not look at it.
    #[default]
    Any,
    /// It is low.
    Low,
    /// It is high.
    High,
    /// It goes from low to high.
    Rises,
    /// It goes from high to low.
    Falls,
    /// It changes.
    Edge,
}

impl When {
    /// All of them, in the order they are shown.
    pub(crate) const ALL: [Self; 6] = [Self::Any, Self::Low, Self::High, Self::Rises, Self::Falls, Self::Edge];

    /// The condition as the device takes it; `None` where the trigger does not look.
    const fn condition(self) -> Option<Condition> {
        match self {
            Self::Any => None,
            Self::Low => Some(Condition::Low),
            Self::High => Some(Condition::High),
            Self::Rises => Some(Condition::Rising),
            Self::Falls => Some(Condition::Falling),
            Self::Edge => Some(Condition::AnyEdge),
        }
    }

    /// Whether it is a change of the level, which not every analyzer sees.
    pub(crate) const fn is_edge(self) -> bool {
        matches!(self, Self::Rises | Self::Falls | Self::Edge)
    }
}

/// What is chosen for one channel of the analyzer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Its number on the device.
    pub channel: Index<Channel, u8>,
    /// Whether it is captured.
    pub is_ticked: bool,
    /// What it does when the trigger comes; kept while it is not captured, and then not asked for.
    pub when: When,
}

/// The settings of the next capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    /// The channels something is chosen for, by their number.
    lines: Vec<Line>,
    /// The samples a second; `None` until the analyzer was asked what it can do.
    #[serde(with = "exact_units::serde::with_unit::option", skip_serializing_if = "Option::is_none")]
    pub(crate) rate: Option<Hz<u64>>,
    /// The samples of each channel.
    pub(crate) samples: Count<Sample, u32>,
    /// Those of them before the trigger; not asked for without one.
    pub(crate) before: Count<Sample, u32>,
    /// The level a high one starts at; `None` leaves it as the device has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) threshold: Option<Threshold>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            rate: None,
            samples: SAMPLES_FIRST,
            before: Count::new(0),
            threshold: None,
        }
    }
}

impl Draft {
    /// Fits the draft to what the analyzer `can` do: channels it does not have go, and a draft without a rate gets as many
    /// channels as sample at the highest rate, and that rate.
    pub(crate) fn fit(&mut self, can: &LaCapabilitiesOwned) {
        self.lines.retain(|line| usize::from(line.channel.get()) < can.channels.len());
        if self.rate.is_some() {
            return;
        }
        let fastest = can.rates.iter().filter_map(|limit| Some((whole_rate(limit.max_rate)?, limit.channels)));
        let Some((rate, channels)) = fastest.max_by_key(|(rate, channels)| (*rate, *channels)) else {
            return;
        };
        self.rate = Some(rate);
        if self.lines.is_empty() {
            for channel in (0..channels.get()).take(can.channels.len()) {
                self.tick(Index::new(channel), true);
            }
        }
    }

    /// What is chosen for `channel`.
    pub(crate) fn line(&self, channel: Index<Channel, u8>) -> Line {
        let found = self.lines.iter().find(|line| line.channel == channel).copied();
        found.unwrap_or(Line { channel, is_ticked: false, when: When::Any })
    }

    fn line_mut(&mut self, channel: Index<Channel, u8>) -> Option<&mut Line> {
        let at = match self.lines.binary_search_by_key(&channel, |line| line.channel) {
            Ok(at) => at,
            Err(at) => {
                self.lines.insert(at, Line { channel, is_ticked: false, when: When::Any });
                at
            }
        };
        self.lines.get_mut(at)
    }

    /// Captures `channel` or not.
    pub(crate) fn tick(&mut self, channel: Index<Channel, u8>, is_ticked: bool) {
        if let Some(line) = self.line_mut(channel) {
            line.is_ticked = is_ticked;
        }
    }

    /// Has the trigger wait until `channel` does `when`.
    pub(crate) fn wait_for(&mut self, channel: Index<Channel, u8>, when: When) {
        if let Some(line) = self.line_mut(channel) {
            line.when = when;
        }
    }

    /// The captured channels, in the order of the device.
    pub(crate) fn ticked(&self) -> impl Iterator<Item = &Line> {
        self.lines.iter().filter(|line| line.is_ticked)
    }

    /// Whether the capture waits for a condition.
    pub(crate) fn has_trigger(&self) -> bool {
        self.ticked().any(|line| line.when != When::Any)
    }

    /// The conditions of the trigger, each with the place of its channel in the list of the captured ones.
    fn conditions(&self) -> Vec<ChannelCondition> {
        let places = (0_u8..).map(Index::new);
        let waits = |(place, line): (Index<Channel, u8>, &Line)| Some(ChannelCondition { channel: place, when: line.when.condition()? });
        places.zip(self.ticked()).filter_map(waits).collect()
    }

    fn threshold(&self) -> Option<Volt> {
        self.threshold.map(|threshold| Volt::milli(threshold.get()))
    }

    fn rate(&self) -> Hertz {
        Hertz::base(self.rate.unwrap_or(Hz::new(0)).get())
    }

    fn channels(&self) -> Vec<Index<Channel, u8>> {
        self.ticked().map(|line| line.channel).collect()
    }

    /// The settings of a capture.
    ///
    /// # Errors
    ///
    /// The text of the refusal, for more channels than a capture lists.
    pub(crate) fn capture(&self) -> Result<CaptureConfigOwned, String> {
        let conditions = self.conditions();
        let (trigger, pre_trigger) = if conditions.is_empty() {
            (TriggerOwned::Now, Count::new(0))
        } else {
            let pattern = TriggerStageOwned::Pattern(MaxLen::new(conditions).map_err(|error| error.to_string())?);
            let stages = MaxLen::new(vec![pattern]).map_err(|error| error.to_string())?;
            (TriggerOwned::Stages(stages), self.before)
        };
        Ok(CaptureConfigOwned {
            channels: MaxLen::new(self.channels()).map_err(|error| error.to_string())?,
            rate: self.rate(),
            samples: self.samples,
            pre_trigger,
            trigger,
            threshold: self.threshold(),
            trigger_out: false,
        })
    }

    /// The settings of a stream of the same channels at the same rate, in a form the analyzer `can` give.
    ///
    /// # Errors
    ///
    /// As [Self::capture].
    pub(crate) fn stream(&self, can: &LaCapabilitiesOwned) -> Result<StreamConfigOwned, String> {
        Ok(StreamConfigOwned {
            channels: MaxLen::new(self.channels()).map_err(|error| error.to_string())?,
            rate: self.rate(),
            encoding: if can.raw { Encoding::Raw } else { Encoding::Transitions },
            flush_interval: None,
            threshold: self.threshold(),
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ww_logic_analyzer::{ChannelInfoOwned, RateLimit, TriggerCapabilities, VoltRange};
    use ww_si::Bytes;

    /// An analyzer of six channels: four at 100 MHz, six at 24 MHz; the threshold of channel 5 can be set.
    pub(crate) fn analyzer() -> LaCapabilitiesOwned {
        let range = VoltRange { min: Volt::milli(800_i32), max: Volt::milli(2_000_i32) };
        let channel = |number: u8| ChannelInfoOwned {
            name: MaxLen::new(format!("D{number}")).expect("a short name"),
            gpio_pin: None,
            threshold: (number == 5).then_some(range),
        };
        let limit = |channels, mega: u32| RateLimit { channels: Count::new(channels), max_rate: Hertz::mega(mega) };
        LaCapabilitiesOwned {
            channels: MaxLen::new((0..6).map(channel).collect()).expect("few channels"),
            rates: MaxLen::new(vec![limit(4, 100), limit(6, 24)]).expect("few limits"),
            memory: Bytes::new(1 << 20),
            storage: Encoding::Raw,
            raw: true,
            transitions: true,
            trigger: TriggerCapabilities {
                max_stages: Count::new(1),
                max_conditions: Count::new(2),
                edges: true,
                uart_byte: false,
                i2c_address: false,
                spi_first_byte: false,
                external: false,
                trigger_out: false,
            },
        }
    }

    /// A draft of `channels`, fitted to [analyzer].
    pub(crate) fn draft(channels: &[u8]) -> Draft {
        let mut draft = Draft::default();
        draft.fit(&analyzer());
        for channel in 0..6 {
            draft.tick(Index::new(channel), channels.contains(&channel));
        }
        draft
    }

    fn places(draft: &Draft) -> Vec<(u8, Condition)> {
        draft.conditions().iter().map(|condition| (condition.channel.get(), condition.when)).collect()
    }

    #[test]
    fn a_new_draft_takes_the_channels_of_the_highest_rate() {
        let mut draft = Draft::default();
        draft.fit(&analyzer());
        let config = draft.capture().expect("few channels");
        let channels: Vec<u8> = config.channels.iter().map(|channel| channel.get()).collect();
        assert_eq!(channels, [0, 1, 2, 3]);
        assert_eq!(config.rate, Hertz::mega(100_u32));
        assert!(matches!(config.trigger, TriggerOwned::Now), "nothing is waited for");
    }

    #[test]
    fn unticking_a_channel_moves_the_places_of_the_trigger() {
        let mut draft = draft(&[1, 3, 4]);
        draft.wait_for(Index::new(1), When::Low);
        draft.wait_for(Index::new(4), When::Falls);
        assert_eq!(places(&draft), [(0, Condition::Low), (2, Condition::Falling)]);
        draft.tick(Index::new(3), false);
        assert_eq!(places(&draft), [(0, Condition::Low), (1, Condition::Falling)]);
        draft.tick(Index::new(1), false);
        assert_eq!(places(&draft), [(0, Condition::Falling)]);
        draft.tick(Index::new(1), true);
        assert_eq!(places(&draft), [(0, Condition::Low), (1, Condition::Falling)], "its condition was kept");
    }

    #[test]
    fn samples_before_the_trigger_are_asked_for_only_with_one() {
        let mut draft = draft(&[0]);
        draft.before = Count::new(50);
        assert_eq!(draft.capture().expect("few channels").pre_trigger, Count::new(0));
        draft.wait_for(Index::new(0), When::Edge);
        assert_eq!(draft.capture().expect("few channels").pre_trigger, Count::new(50));
    }

    #[test]
    fn a_saved_draft_reads_back_and_loses_the_channels_another_device_lacks() {
        let mut draft = draft(&[0, 5]);
        draft.wait_for(Index::new(5), When::High);
        draft.threshold = Some(Threshold::new(1_650));
        let text = serde_json::to_string(&draft).expect("it writes");
        let mut read: Draft = serde_json::from_str(&text).expect("it reads");
        assert_eq!(read, draft, "{text}");
        let mut can = analyzer();
        can.channels = MaxLen::new(can.channels.iter().take(3).cloned().collect()).expect("few channels");
        read.fit(&can);
        let left: Vec<u8> = read.ticked().map(|line| line.channel.get()).collect();
        assert_eq!(left, [0]);
        assert_eq!(serde_json::from_str::<Draft>("{}").expect("an old layout"), Draft::default());
    }

    #[test]
    fn a_stream_asks_for_the_form_the_analyzer_gives() {
        let mut can = analyzer();
        let encoding = |can: &LaCapabilitiesOwned| draft(&[2]).stream(can).expect("few channels").encoding;
        assert_eq!(encoding(&can), Encoding::Raw);
        can.raw = false;
        assert_eq!(encoding(&can), Encoding::Transitions);
    }
}
