//! Why a value is not taken, and why there is no connection.

use core::fmt::{Display, Formatter};
use sw_capture_api::{MADE_CHANNELS_MAX, NAME_MAX};
use sw_client::ConnectError;
use ww_si::Millis;

use crate::state::NAMES_MAX;

/// Why [crate::OwnTracks::open] made no connection.
#[derive(Debug)]
pub enum OpenError {
    /// The app is not running, or does not take the program.
    Connect(ConnectError),
    /// The app took the program, but did not tell its time.
    Clock(wire_weaver::call::ErrorKind, String),
    /// The thread that sends did not start.
    Thread(std::io::Error),
    /// The app did not answer in time.
    Slow(Millis<u32>),
}

impl Display for OpenError {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Connect(error) => write!(f, "{error}"),
            Self::Clock(_, why) => write!(f, "Scopewright does not tell its time, it may be too old for this program: {why}"),
            Self::Thread(error) => write!(f, "the thread that sends the values did not start: {error}"),
            Self::Slow(limit) => write!(f, "Scopewright did not answer within {limit}"),
        }
    }
}

impl core::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Connect(error) => Some(error),
            Self::Thread(error) => Some(error),
            Self::Clock(..) | Self::Slow(_) => None,
        }
    }
}

/// Why a value was not taken. Nothing of the call was, not even a part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogError {
    /// The name is blank or too long.
    Name(String),
    /// The program has [NAMES_MAX] tracks already.
    TooManyNames,
    /// The timeline has no such unit.
    NoUnit(String),
    /// The value does not convert to the unit of its track.
    Unit {
        /// The track.
        name: String,
        /// The unit of the value; empty for a plain number.
        given: String,
        /// The unit of the track; empty for plain numbers.
        track: String,
    },
    /// The track holds samples at a rate, or values, and this is the other.
    Kind(String),
    /// The rate is no pace of samples, or not that of the track.
    Rate(String),
    /// The samples do not fill whole rows of 1 to [MADE_CHANNELS_MAX] channels, or the track has another number of them.
    Channels(String),
    /// The time given is before the last value of the track.
    Order(String),
    /// [crate::Mode::Record]: the app took nothing for so long.
    Waited(Millis<u32>),
    /// [crate::Mode::Record]: values were lost before this one, for this reason.
    Lost(String),
    /// The program closed the connection.
    Closed,
}

impl Display for LogError {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Name(name) => write!(f, "a name has 1 to {NAME_MAX} bytes, not {name:?}"),
            Self::TooManyNames => write!(f, "a program has at most {NAMES_MAX} names"),
            Self::NoUnit(unit) => write!(f, "the timeline has no unit {unit}: convert the value to a unit with a name"),
            Self::Unit { name, given, track } => {
                write!(f, "{name:?} holds {}, as its first value did; {} does not convert", shown(track), shown(given))
            }
            Self::Kind(name) | Self::Rate(name) | Self::Channels(name) | Self::Order(name) => {
                write!(f, "{name:?}: ")?;
                self.write_misfit(f)
            }
            Self::Waited(limit) => write!(f, "Scopewright took no values for {limit}"),
            Self::Lost(why) => write!(f, "values were lost: {why}"),
            Self::Closed => f.write_str("the connection to Scopewright was closed by this program"),
        }
    }
}

impl LogError {
    /// Why the values do not go on their track, after its name.
    fn write_misfit(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Kind(_) => f.write_str("it holds either samples at a rate or single values, as its first ones were"),
            Self::Rate(_) => f.write_str("a rate is above 0, one sample a day to 1 GHz, and stays the same for a name"),
            Self::Channels(_) => write!(f, "samples come in whole rows of 1 to {MADE_CHANNELS_MAX} channels, as many each time"),
            _ => f.write_str("the time given is before the last value"),
        }
    }
}

/// The unit `symbol` in a text; an empty one stands for plain numbers.
fn shown(symbol: &str) -> &str {
    if symbol.is_empty() { "plain numbers" } else { symbol }
}

impl core::error::Error for LogError {}
