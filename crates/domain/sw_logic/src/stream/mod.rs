//! A stream of an analyzer (LA-2): what is asked for and what fits it, its chunks as levels ([StreamLevels]), and the
//! recording that grows from them ([StreamWriter]).
//!
//! A stream has no end of its own, and what a device lost of it is a gap: no level is made up for it.

mod levels;
mod write;

pub use levels::{StreamFault, StreamLevels, WAITING_MAX};
pub use write::{StreamError, StreamRun, StreamWriter, length};

use crate::check::ConfigFault;
use crate::rate;
use core::fmt;
use ww_logic_analyzer::{Encoding, LaCapabilitiesOwned, MAX_CHANNELS, StreamCapabilitiesOwned, StreamConfigOwned};
use ww_si::units::{Channel, Item};
use ww_si::{Count, Hertz, Index};

/// Most levels a second that are recorded, all channels together: 25 MHz of 8 channels, 100 MHz of 2.
///
/// A level is pushed as a byte. Those of 32 channels at 100 MHz, 3.2 GB a second, were measured to take 13 times as long
/// as they last, so about 246 million a second keep up; this leaves a fifth of it for the rest of the app.
pub const LEVELS_RATE_MAX: Count<Item, u32> = Count::new(200_000_000);

/// Why a stream is not asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StreamRefusal {
    /// The channels, the rate or the threshold do not fit the analyzer.
    Config(ConfigFault),
    /// The analyzer does not stream in this encoding.
    NoEncoding(Encoding),
    /// So many channels at that rate are more than is recorded as fast as it comes.
    NotSustained {
        /// The channels chosen.
        channels: usize,
        /// The highest rate for them, in whole kilohertz.
        rate_max: Hertz,
    },
}

impl fmt::Display for StreamRefusal {
    /// Why, in at most 64 bytes: the most an answer of a command holds.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(fault) => write!(f, "{fault}"),
            Self::NoEncoding(Encoding::Raw) => f.write_str("the analyzer does not stream raw samples"),
            Self::NoEncoding(Encoding::Transitions) => f.write_str("the analyzer does not stream transitions"),
            Self::NoEncoding(_) => f.write_str("this version does not know the encoding"),
            Self::NotSustained { channels, rate_max } => {
                write!(f, "{channels} channels are recorded at up to {:.3} MHz", rate_max.to_f64_in(ww_si::Prefix::Mega))
            }
        }
    }
}

impl core::error::Error for StreamRefusal {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Config(fault) => Some(fault),
            Self::NoEncoding(_) | Self::NotSustained { .. } => None,
        }
    }
}

impl From<ConfigFault> for StreamRefusal {
    fn from(fault: ConfigFault) -> Self {
        Self::Config(fault)
    }
}

/// Checks `config` against what the stream `can` do, against the channels of its `analyzer` where the device has one that
/// tells them, and against what is recorded as fast as it comes.
///
/// # Errors
///
/// The first [StreamRefusal].
pub fn check(
    config: &StreamConfigOwned,
    analyzer: Option<&LaCapabilitiesOwned>,
    can: &StreamCapabilitiesOwned,
) -> Result<(), StreamRefusal> {
    channels(&config.channels, analyzer.map_or(MAX_CHANNELS, |analyzer| analyzer.channels.len()))?;
    if rate::exact(config.rate).is_none() {
        return Err(ConfigFault::NoRate.into());
    }
    fits_link(config, can)?;
    let has_threshold = |analyzer: &LaCapabilitiesOwned| {
        let of = |channel: &Index<Channel, u8>| analyzer.channels.get(usize::from(channel.get()));
        config.channels.iter().filter_map(of).any(|channel| channel.threshold.is_some())
    };
    if config.threshold.is_some() && !analyzer.is_none_or(has_threshold) {
        return Err(ConfigFault::NoThreshold.into());
    }
    sustained(config.channels.len(), config.rate)
}

/// Checks that so many `channels` at `rate` are recorded as fast as they come.
///
/// # Errors
///
/// [StreamRefusal::NotSustained] with the highest rate for them.
pub fn sustained(channels: usize, rate: Hertz) -> Result<(), StreamRefusal> {
    let (num, den) = rate::exact(rate).ok_or(ConfigFault::NoRate)?.parts();
    let levels_max = u128::from(LEVELS_RATE_MAX.get());
    if u128::from(num) * channels as u128 <= levels_max * u128::from(den) {
        return Ok(());
    }
    let kilohertz_max = LEVELS_RATE_MAX.get() / u32::try_from(channels).unwrap_or(u32::MAX).max(1) / 1000;
    Err(StreamRefusal::NotSustained { channels, rate_max: Hertz::kilo(kilohertz_max) })
}

/// Checks the channels `asked` for, of an analyzer that has so many.
fn channels(asked: &[Index<Channel, u8>], channels: usize) -> Result<(), ConfigFault> {
    if asked.is_empty() {
        return Err(ConfigFault::NoChannel);
    }
    if let Some(channel) = asked.iter().find(|channel| usize::from(channel.get()) >= channels) {
        return Err(ConfigFault::UnknownChannel { channel: *channel, channels });
    }
    let twice = asked
        .iter()
        .enumerate()
        .find(|(at, channel)| asked.iter().take(*at).any(|before| before == *channel));
    twice.map_or(Ok(()), |(_, channel)| Err(ConfigFault::Twice { channel: *channel }))
}

/// Checks the encoding and the rate of `config` against what the link carries.
fn fits_link(config: &StreamConfigOwned, can: &StreamCapabilitiesOwned) -> Result<(), StreamRefusal> {
    let channels = config.channels.len();
    let rate_max = match config.encoding {
        Encoding::Raw if !can.raw_rates.is_empty() => {
            let limits = can.raw_rates.iter().filter(|limit| usize::from(limit.channels.get()) >= channels);
            limits.map(|limit| limit.max_rate).max_by(|a, b| a.to_f64().total_cmp(&b.to_f64()))
        }
        Encoding::Transitions if can.transitions_rate.is_some() => can.transitions_rate,
        encoding => return Err(StreamRefusal::NoEncoding(encoding)),
    };
    match rate_max {
        Some(max) if config.rate.to_f64() <= max.to_f64() => Ok(()),
        rate_max => Err(ConfigFault::TooFast { channels, rate_max }.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;
    use ww_logic_analyzer::RateLimit;

    fn config(channels: &[u8], rate: Hertz, encoding: Encoding) -> StreamConfigOwned {
        StreamConfigOwned {
            channels: MaxLen::new(channels.iter().map(|at| Index::new(*at)).collect()).expect("few channels"),
            rate,
            encoding,
            flush_interval: None,
            threshold: None,
        }
    }

    fn can() -> StreamCapabilitiesOwned {
        let limit = |channels, mega: u32| RateLimit { channels: Count::new(channels), max_rate: Hertz::mega(mega) };
        StreamCapabilitiesOwned {
            raw_rates: MaxLen::new(vec![limit(2, 100), limit(8, 25)]).expect("few limits"),
            transitions_rate: Some(Hertz::mega(100_u32)),
        }
    }

    #[test]
    fn a_stream_the_link_or_the_app_does_not_carry_is_refused_with_the_limit() {
        let told = |channels: &[u8], mega: u32, encoding| {
            check(&config(channels, Hertz::mega(mega), encoding), None, &can()).map_err(|refusal| refusal.to_string())
        };
        assert_eq!(told(&[0, 1], 100, Encoding::Raw), Ok(()));
        assert_eq!(told(&[0, 1, 2], 100, Encoding::Raw), Err("3 channels sample at up to 25 MHz".to_owned()));
        let above = "3 channels are recorded at up to 66.666 MHz".to_owned();
        assert_eq!(told(&[0, 1, 2], 100, Encoding::Transitions), Err(above));
        assert_eq!(told(&[], 1, Encoding::Raw), Err("no channel is chosen".to_owned()));
        assert_eq!(told(&[4, 4], 1, Encoding::Raw), Err("channel 4 is chosen twice".to_owned()));
        assert_eq!(told(&[32], 1, Encoding::Raw), Err("no channel 32: the analyzer has 32, from 0".to_owned()));
        let without = StreamCapabilitiesOwned { transitions_rate: None, ..can() };
        let refused = check(&config(&[0], Hertz::mega(1_u32), Encoding::Transitions), None, &without);
        assert_eq!(refused, Err(StreamRefusal::NoEncoding(Encoding::Transitions)));
    }

    #[test]
    fn the_rate_told_as_the_highest_is_taken_and_every_reason_fits_an_answer() {
        for channels in 1..=MAX_CHANNELS {
            let refusal = sustained(channels, Hertz::giga(1_u32)).expect_err("too fast for any");
            assert!(refusal.to_string().len() <= 64, "{refusal}");
            let StreamRefusal::NotSustained { rate_max, .. } = refusal else {
                panic!("{refusal}")
            };
            assert_eq!(sustained(channels, rate_max), Ok(()), "{channels} channels at {rate_max:?}");
        }
    }
}
