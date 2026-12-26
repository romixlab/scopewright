//! Why the file of a network makes no chart.

use crate::files::ReadError;
use crate::{NoChart, RadioError};
use ve_chart_kinds::radio::network::NetworkError;
use ve_chart_kinds::radio::touchstone::TouchstoneError;
use ve_chart_kinds::radio::{SmithError, SweepError};

/// Why the file of a network makes no chart.
#[derive(Debug)]
pub enum NetworkProblem {
    /// The file does not read.
    Unread(ReadError),
    /// It is no Touchstone file.
    Touchstone(TouchstoneError),
    /// Its numbers are of no network.
    Network(NetworkError),
    /// The network has no such S-parameter.
    NoParameter {
        /// The port it goes to and the one it comes from, counted from 1.
        ports: [usize; 2],
        /// How many ports the network has.
        ports_max: usize,
    },
    /// A Smith chart was asked for what passes from port to port.
    NoReflection {
        /// The port it goes to and the one it comes from, counted from 1.
        ports: [usize; 2],
    },
    /// The ports whose reflections are asked for have different reference resistances.
    References,
    /// The Smith chart refuses the numbers.
    Smith(SmithError),
    /// The chart of S-parameters refuses the numbers.
    Sweep(SweepError),
}

impl core::fmt::Display for NetworkProblem {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unread(error) => write!(f, "{error}"),
            Self::Touchstone(error) => write!(f, "this is no Touchstone file that can be read: {error}"),
            Self::Network(error) => write!(f, "{error}"),
            Self::NoParameter { ports: [to, from], ports_max } => {
                write!(f, "the file has no S-parameter from port {from} to port {to}: its network has {ports_max} ports")
            }
            Self::NoReflection { ports: [to, from] } => {
                write!(
                    f,
                    "a Smith chart shows reflections, and from port {from} to port {to} a signal passes: S-parameters shows it"
                )
            }
            Self::References => f.write_str("these ports have different reference resistances: show one of them at a time"),
            Self::Smith(error) => write!(f, "{error}"),
            Self::Sweep(error) => write!(f, "{error}"),
        }
    }
}

impl core::error::Error for NetworkProblem {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Unread(error) => Some(error),
            Self::Touchstone(error) => Some(error),
            Self::Network(error) => Some(error),
            Self::Smith(error) => Some(error),
            Self::Sweep(error) => Some(error),
            Self::NoParameter { .. } | Self::NoReflection { .. } | Self::References => None,
        }
    }
}

impl From<ReadError> for NetworkProblem {
    fn from(error: ReadError) -> Self {
        Self::Unread(error)
    }
}

impl From<TouchstoneError> for NetworkProblem {
    fn from(error: TouchstoneError) -> Self {
        Self::Touchstone(error)
    }
}

impl From<NetworkError> for NetworkProblem {
    fn from(error: NetworkError) -> Self {
        Self::Network(error)
    }
}

impl From<NetworkProblem> for NoChart {
    fn from(error: NetworkProblem) -> Self {
        Self::Radio(RadioError::Network(error))
    }
}
