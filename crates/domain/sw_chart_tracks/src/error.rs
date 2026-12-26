//! Why a description makes no chart.

use crate::{ChartKind, NetworkProblem};
use eventfull_store::StoreError;
use ve_chart_kinds::protocol::ProtocolError;
use ve_chart_kinds::radio::{ConstellationError, MaskError, WaterfallError};
use ve_chart_kinds::timing::TimingError;

/// A description of a chart that cannot be read, or says what does not go.
#[derive(Debug)]
pub struct SpecError {
    /// The field at fault, as `tracks.from[0].track`; empty for the whole of it.
    pub field: String,
    /// Why, in words.
    pub why: String,
}

impl SpecError {
    pub(crate) fn new(field: impl Into<String>, why: impl Into<String>) -> Self {
        Self { field: field.into(), why: why.into() }
    }
}

impl core::fmt::Display for SpecError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.field.is_empty() {
            f.write_str(&self.why)
        } else {
            write!(f, "{}: {}", self.field, self.why)
        }
    }
}

impl core::error::Error for SpecError {}

/// Why tracks make no chart.
#[derive(Debug)]
pub enum NoChart {
    /// The project holds no track that the chart reads.
    NoTrack,
    /// The items of a track are of no type the app knows the senders of, and the description names no fields.
    NoPreset,
    /// The tracks do not have what the chart needs.
    Lacks(ChartKind, &'static str),
    /// No item starts in the span, or none has what the chart needs.
    Empty,
    /// The tracks are of two runs, or are stored apart.
    Apart,
    /// The tracks cannot be read as messages or frames.
    Inputs(eventfull_chart_inputs::Error),
    /// The samples of a track cannot be read as a signal.
    Signal(eventfull_follow::InputError),
    /// The store refused a read.
    Store(StoreError),
    /// The kind refuses what was read.
    Kind(ProtocolError),
    /// A kind of timing refuses what was read.
    Timing(TimingError),
    /// A kind of radio refuses what was read.
    Radio(RadioError),
    /// It was asked to stop.
    Stopped,
}

impl core::fmt::Display for NoChart {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoTrack => f.write_str("the project holds no such track"),
            Self::NoPreset => f.write_str("nothing says who sends these items: name the fields in tracks.from[].fields"),
            Self::Lacks(_, why) => f.write_str(why),
            Self::Empty => f.write_str("nothing to draw in this span: select a longer one, or read all of the track"),
            Self::Apart => f.write_str("the tracks are of two recordings: a chart reads tracks of one"),
            Self::Inputs(eventfull_chart_inputs::Error::TooManyNames(max)) => {
                write!(f, "more than {max} partners: select a shorter span on the timeline")
            }
            Self::Inputs(error) => write!(f, "{error}"),
            Self::Signal(error) => write!(f, "{error}"),
            Self::Store(error) => write!(f, "{error}"),
            Self::Kind(error) => write!(f, "{error}"),
            Self::Timing(error) => write!(f, "{error}"),
            Self::Radio(error) => write!(f, "{error}"),
            Self::Stopped => f.write_str("stopped"),
        }
    }
}

impl core::error::Error for NoChart {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Inputs(error) => Some(error),
            Self::Signal(error) => Some(error),
            Self::Store(error) => Some(error),
            Self::Kind(error) => Some(error),
            Self::Timing(error) => Some(error),
            Self::Radio(error) => Some(error),
            _ => None,
        }
    }
}

impl From<StoreError> for NoChart {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<eventfull_chart_inputs::Error> for NoChart {
    fn from(error: eventfull_chart_inputs::Error) -> Self {
        match error {
            eventfull_chart_inputs::Error::Store(error) => Self::Store(error),
            error => Self::Inputs(error),
        }
    }
}

impl From<ProtocolError> for NoChart {
    fn from(error: ProtocolError) -> Self {
        match error {
            ProtocolError::TooFew { .. } => Self::Empty,
            error => Self::Kind(error),
        }
    }
}

/// Why a kind of radio makes no chart of what was read.
#[derive(Debug)]
pub enum RadioError {
    /// The constellation.
    Constellation(ConstellationError),
    /// The mask, or the spectrum against it.
    Mask(MaskError),
    /// The waterfall.
    Waterfall(WaterfallError),
    /// A chart of a network, or its file.
    Network(NetworkProblem),
}

impl core::fmt::Display for RadioError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Constellation(error) => write!(f, "{error}"),
            Self::Mask(error) => write!(f, "{error}"),
            Self::Waterfall(error) => write!(f, "{error}"),
            Self::Network(error) => write!(f, "{error}"),
        }
    }
}

impl core::error::Error for RadioError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Constellation(error) => Some(error),
            Self::Mask(error) => Some(error),
            Self::Waterfall(error) => Some(error),
            Self::Network(error) => Some(error),
        }
    }
}

impl From<ConstellationError> for NoChart {
    fn from(error: ConstellationError) -> Self {
        Self::Radio(RadioError::Constellation(error))
    }
}

impl From<MaskError> for NoChart {
    fn from(error: MaskError) -> Self {
        Self::Radio(RadioError::Mask(error))
    }
}

impl From<WaterfallError> for NoChart {
    fn from(error: WaterfallError) -> Self {
        Self::Radio(RadioError::Waterfall(error))
    }
}

impl From<TimingError> for NoChart {
    fn from(error: TimingError) -> Self {
        Self::Timing(error)
    }
}
