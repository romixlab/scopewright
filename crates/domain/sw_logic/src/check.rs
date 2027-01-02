//! What a capture is asked for, checked against what the analyzer can do and what a lane holds.
//!
//! The device decides in the end; this tells a person sooner and in words, and refuses what no device is asked for.

use core::fmt;
use ww_logic_analyzer::{CaptureConfigOwned, Condition, LaCapabilitiesOwned, TriggerCapabilities, TriggerOwned, TriggerStageOwned};
use ww_si::units::{Channel, Item, Sample};
use ww_si::{Count, Hertz, Index};

/// Most levels of one capture, one for each channel and sample: 2^30.
///
/// The store keeps only where the channels change, but how often they do is known once the samples are read.
pub const LEVELS_MAX: Count<Item, u64> = Count::new(1 << 30);

/// Why a capture is not asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConfigFault {
    /// No channel is chosen.
    NoChannel,
    /// The analyzer has no such channel.
    UnknownChannel {
        /// The one asked for.
        channel: Index<Channel, u8>,
        /// How many it has.
        channels: usize,
    },
    /// A channel is chosen twice.
    Twice {
        /// Which.
        channel: Index<Channel, u8>,
    },
    /// The rate is not above zero.
    NoRate,
    /// The analyzer does not sample that many channels so fast.
    TooFast {
        /// The channels chosen.
        channels: usize,
        /// The highest rate for them; `None` when it takes no so many at all.
        rate_max: Option<Hertz>,
    },
    /// No sample is asked for.
    NoSamples,
    /// More samples before the trigger than there are.
    PreTrigger,
    /// The trigger does not fit.
    Trigger(TriggerFault),
    /// A threshold is asked for, and no channel chosen has one that can be set.
    NoThreshold,
    /// More levels than a capture holds.
    TooManyLevels {
        /// The levels asked for.
        levels: Count<Item, u64>,
    },
}

/// Why a trigger does not fit the analyzer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TriggerFault {
    /// The analyzer has no such trigger.
    Unknown,
    /// It has more steps than the analyzer takes, or none.
    Stages {
        /// The most it takes.
        stages_max: Count<Item, u8>,
    },
    /// A step has more conditions than the analyzer takes, or none.
    Conditions {
        /// The most it takes.
        conditions_max: Count<Item, u8>,
    },
    /// It looks at a channel that is not captured.
    NotCaptured {
        /// Its place in the list of channels.
        place: Index<Channel, u8>,
    },
    /// The analyzer has no trigger output.
    NoOutput,
}

impl fmt::Display for TriggerFault {
    /// In at most 64 bytes, as [ConfigFault].
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("the analyzer has no such trigger"),
            Self::Stages { stages_max } => write!(f, "a trigger of this analyzer has 1 to {} steps", stages_max.get()),
            Self::Conditions { conditions_max } => write!(f, "a step of the trigger has 1 to {} conditions", conditions_max.get()),
            Self::NotCaptured { place } => write!(f, "the trigger looks at channel {} of the list: none", place.get()),
            Self::NoOutput => f.write_str("the analyzer has no trigger output"),
        }
    }
}

impl core::error::Error for TriggerFault {}

impl From<TriggerFault> for ConfigFault {
    fn from(fault: TriggerFault) -> Self {
        Self::Trigger(fault)
    }
}

impl ConfigFault {
    /// Why, for one that names no number.
    const fn plain(&self) -> Option<&'static str> {
        Some(match self {
            Self::NoChannel => "no channel is chosen",
            Self::NoRate => "the rate has to be above zero",
            Self::NoSamples => "no sample is asked for",
            Self::PreTrigger => "more samples before the trigger than in all",
            Self::NoThreshold => "the threshold of these channels cannot be set",
            _ => return None,
        })
    }

    /// Why, in at most 64 bytes: the most an answer of a command holds.
    fn text(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownChannel { channel, channels } => {
                write!(f, "no channel {}: the analyzer has {channels}, from 0", channel.get())
            }
            Self::Twice { channel } => write!(f, "channel {} is chosen twice", channel.get()),
            Self::TooFast { channels, rate_max: Some(max) } => {
                write!(f, "{channels} channels sample at up to {} MHz", max.to_f64_in(ww_si::Prefix::Mega))
            }
            Self::TooFast { channels, rate_max: None } => write!(f, "the analyzer does not sample {channels} channels at once"),
            Self::Trigger(fault) => fmt::Display::fmt(fault, f),
            Self::TooManyLevels { levels } => write!(f, "{} levels, at most {} are taken", levels.get(), LEVELS_MAX.get()),
            plain => f.write_str(plain.plain().unwrap_or("the settings do not fit the analyzer")),
        }
    }
}

impl fmt::Display for ConfigFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.text(f)
    }
}

impl core::error::Error for ConfigFault {}

/// The levels a capture of `samples` samples of so many `channels` has.
#[must_use]
pub fn levels_of(channels: usize, samples: Count<Sample, u32>) -> Count<Item, u64> {
    Count::new(u64::from(samples.get()).saturating_mul(channels as u64))
}

/// Checks `config` against what the analyzer `can` do, and against what a lane holds.
///
/// # Errors
///
/// The first [ConfigFault].
pub fn check(config: &CaptureConfigOwned, can: &LaCapabilitiesOwned) -> Result<(), ConfigFault> {
    channels(config, can)?;
    rate(config, can)?;
    let (samples, before) = (config.samples.get(), config.pre_trigger.get());
    if samples == 0 {
        return Err(ConfigFault::NoSamples);
    }
    if before > samples {
        return Err(ConfigFault::PreTrigger);
    }
    let levels = levels_of(config.channels.len(), config.samples);
    if levels > LEVELS_MAX {
        return Err(ConfigFault::TooManyLevels { levels });
    }
    if config.trigger_out && !can.trigger.trigger_out {
        return Err(TriggerFault::NoOutput.into());
    }
    threshold(config, can)?;
    Ok(trigger(&config.trigger, config.channels.len(), &can.trigger)?)
}

fn channels(config: &CaptureConfigOwned, can: &LaCapabilitiesOwned) -> Result<(), ConfigFault> {
    if config.channels.is_empty() {
        return Err(ConfigFault::NoChannel);
    }
    for (at, channel) in config.channels.iter().enumerate() {
        if usize::from(channel.get()) >= can.channels.len() {
            return Err(ConfigFault::UnknownChannel { channel: *channel, channels: can.channels.len() });
        }
        if config.channels.iter().take(at).any(|before| before == channel) {
            return Err(ConfigFault::Twice { channel: *channel });
        }
    }
    Ok(())
}

fn rate(config: &CaptureConfigOwned, can: &LaCapabilitiesOwned) -> Result<(), ConfigFault> {
    if crate::rate::exact(config.rate).is_none() {
        return Err(ConfigFault::NoRate);
    }
    let channels = config.channels.len();
    let limits = can.rates.iter().filter(|limit| usize::from(limit.channels.get()) >= channels);
    let highest = limits.map(|limit| limit.max_rate).max_by(|a, b| a.to_f64().total_cmp(&b.to_f64()));
    match highest {
        Some(max) if config.rate.to_f64() <= max.to_f64() => Ok(()),
        rate_max => Err(ConfigFault::TooFast { channels, rate_max }),
    }
}

fn threshold(config: &CaptureConfigOwned, can: &LaCapabilitiesOwned) -> Result<(), ConfigFault> {
    let has_threshold =
        |channel: &Index<Channel, u8>| can.channels.get(usize::from(channel.get())).is_some_and(|channel| channel.threshold.is_some());
    if config.threshold.is_some() && !config.channels.iter().any(has_threshold) {
        return Err(ConfigFault::NoThreshold);
    }
    Ok(())
}

fn trigger(trigger: &TriggerOwned, captured: usize, can: &TriggerCapabilities) -> Result<(), TriggerFault> {
    match trigger {
        TriggerOwned::Now => Ok(()),
        TriggerOwned::External { .. } if can.external => Ok(()),
        TriggerOwned::Stages(stages) => {
            if stages.is_empty() || stages.len() > usize::from(can.max_stages.get()) {
                return Err(TriggerFault::Stages { stages_max: can.max_stages });
            }
            stages.iter().try_for_each(|step| stage(step, captured, can))
        }
        _ => Err(TriggerFault::Unknown),
    }
}

fn stage(stage: &TriggerStageOwned, captured: usize, can: &TriggerCapabilities) -> Result<(), TriggerFault> {
    let (is_known, places) = match stage {
        TriggerStageOwned::Pattern(conditions) => {
            if conditions.is_empty() || conditions.len() > usize::from(can.max_conditions.get()) {
                return Err(TriggerFault::Conditions { conditions_max: can.max_conditions });
            }
            let is_known = |when| match when {
                Condition::Low | Condition::High => true,
                Condition::Rising | Condition::Falling | Condition::AnyEdge => can.edges,
                _ => false,
            };
            let all = conditions.iter().all(|condition| is_known(condition.when));
            (all, conditions.iter().map(|condition| condition.channel).collect())
        }
        TriggerStageOwned::UartByte { channel, .. } => (can.uart_byte, vec![*channel]),
        TriggerStageOwned::I2cAddress { scl, sda, .. } => (can.i2c_address, vec![*scl, *sda]),
        TriggerStageOwned::SpiFirstByte { cs, sck, data, .. } => (can.spi_first_byte, vec![*cs, *sck, *data]),
        _ => (false, Vec::new()),
    };
    if !is_known {
        return Err(TriggerFault::Unknown);
    }
    let outside = places.into_iter().find(|place| usize::from(place.get()) >= captured);
    outside.map_or(Ok(()), |place| Err(TriggerFault::NotCaptured { place }))
}
