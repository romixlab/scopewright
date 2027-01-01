//! Why a command of panel files did nothing.

use crate::PANEL_WHY_MAX;
use ww_api::prelude::*;
use ww_si::IndexFrom1;
use ww_si::units::{Char, Line};

/// Why a command of panel files did nothing.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum PanelError<'i> {
    /// The project has no panel of that name.
    NoPanel,
    /// The file of the panel does not read.
    NotRead {
        /// Why.
        why: MaxLen<&'i str, PANEL_WHY_MAX>,
    },
    /// The file is no panel: its first fault.
    BadText {
        /// The line, 1 the first.
        line: IndexFrom1<Line, u32>,
        /// The character in it, 1 the first.
        column: IndexFrom1<Char, u32>,
        /// What is wrong there.
        why: MaxLen<&'i str, PANEL_WHY_MAX>,
    },
    /// `devices` names an entry that is no device of the panel, or one twice.
    BadDevices,
    /// The panel has no part of that id.
    NoPart,
    /// The part is not one of those the command is for.
    OtherPart {
        /// What to do instead.
        why: MaxLen<&'i str, PANEL_WHY_MAX>,
    },
    /// The part is off now.
    Off {
        /// Why.
        why: MaxLen<&'i str, PANEL_WHY_MAX>,
    },
    /// The part does not take the value.
    BadValue {
        /// Why.
        why: MaxLen<&'i str, PANEL_WHY_MAX>,
    },
    /// The command behind it did nothing.
    NotDone {
        /// Why.
        why: MaxLen<&'i str, PANEL_WHY_MAX>,
    },
}
ww_api::api_error!(PanelError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(PanelErrorOwned);

#[cfg(feature = "std")]
impl core::fmt::Display for PanelErrorOwned {
    // spirit-level: allow(function-complexity) one sentence per variant, a split would scatter them
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoPanel => f.write_str("the project has no panel of that name: panels.list lists them"),
            Self::NotRead { why } => write!(f, "the file of the panel does not read: {}", why.as_str()),
            Self::BadText { line, column, why } => {
                write!(f, "line {}, character {}: {}", line.get(), column.get(), why.as_str())
            }
            Self::BadDevices => f.write_str("devices names each device of the panel at most once, by its id there"),
            Self::NoPart => f.write_str("the panel has no part of that id: panels.read lists them"),
            Self::OtherPart { why } => f.write_str(why.as_str()),
            Self::Off { why } => write!(f, "the part is off: {}", why.as_str()),
            Self::BadValue { why } => write!(f, "the part does not take it: {}", why.as_str()),
            Self::NotDone { why } => write!(f, "nothing was changed: {}", why.as_str()),
            Self::Unknown(_) => f.write_str("nothing was done, for a reason this program does not know"),
        }
    }
}
