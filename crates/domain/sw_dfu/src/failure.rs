//! Where an update stopped, why, and what it left in the flash.

use std::error::Error as StdError;
use std::fmt;
use wire_weaver::call::{CallError, Source};
use ww_dfu::Error as DfuError;
use ww_firmware_info::VersionOwned;

use crate::version_text;

/// The steps of an update, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    /// The connection, the image and its sum are looked at.
    Check,
    /// The device restarts into its bootloader.
    Restart,
    /// The image goes into the flash.
    Write,
    /// The new firmware starts and answers.
    Back,
}

/// What an update that failed left in the flash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flash {
    /// The old firmware is whole.
    Untouched,
    /// The old firmware is gone and the new one is not whole.
    Partial,
    /// The new image is whole.
    Written,
}

/// Why a device refused to restart into its bootloader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal(pub DfuError);

/// Why a step failed.
#[derive(Debug)]
pub enum Cause {
    /// The image is not the one the release names: its sum differs.
    SumDiffers,
    /// The restart was refused, or its call failed on its way.
    Restart(CallError<Refusal>),
    /// The device came back with another version than the release's.
    OtherVersion {
        /// The version of the release.
        wanted: VersionOwned,
        /// The version the device told.
        told: VersionOwned,
    },
    /// What the updater met.
    Updater(Source),
}

/// An update that stopped.
#[derive(Debug)]
pub struct Failure {
    /// The role of the device.
    pub role: String,
    /// The step that failed.
    pub step: Step,
    /// Why it failed.
    pub cause: Cause,
    /// What was in the flash before it: [Flash::Partial] when it was to finish an update that broke.
    pub before: Flash,
}

impl Failure {
    /// What the update left in the flash.
    ///
    /// The bootloader erases before it writes, so a write that failed at once also counts as [Flash::Partial].
    pub fn flash(&self) -> Flash {
        match self.step {
            Step::Check | Step::Restart => self.before,
            Step::Write => Flash::Partial,
            Step::Back => Flash::Written,
        }
    }

    /// Whether the restart was never sent: the person or the policy said no. The device then did nothing.
    pub fn is_unsent(&self) -> bool {
        matches!(self.cause, Cause::Restart(CallError::Denied(_)))
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            DfuError::Unsupported => "This firmware cannot restart into its bootloader.",
            DfuError::Busy => "Another update of this device is under way.",
            DfuError::WrongState(_) => "The device is still busy with its last update.",
            _ => "The device refused to restart into its bootloader.",
        })
    }
}

impl StdError for Refusal {}

impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SumDiffers => f.write_str("The sum of the image differs."),
            Self::Restart(refused) => fmt::Display::fmt(refused, f),
            Self::OtherVersion { wanted, told } => {
                write!(f, "The device runs {}, not {}.", version_text(told), version_text(wanted))
            }
            Self::Updater(source) => fmt::Display::fmt(source, f),
        }
    }
}

impl StdError for Cause {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::SumDiffers | Self::OtherVersion { .. } => None,
            Self::Restart(refused) => refused.source(),
            Self::Updater(source) => source.source(),
        }
    }
}

impl From<Source> for Cause {
    fn from(source: Source) -> Self {
        Self::Updater(source)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.flash() {
            Flash::Untouched => "Nothing was written.",
            Flash::Partial => "The image is not whole. The device waits in its bootloader.",
            Flash::Written => "The image is written, but the new firmware is not confirmed.",
        })?;
        write!(f, " {}", self.cause)
    }
}

impl StdError for Failure {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(&self.cause)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(step: Step, cause: Cause) -> Failure {
        Failure {
            role: "portwright0".to_owned(),
            step,
            cause,
            before: Flash::Untouched,
        }
    }

    #[test]
    fn a_failure_says_what_it_left_in_the_flash() {
        let sum = failure(Step::Check, Cause::SumDiffers);
        assert_eq!(sum.flash(), Flash::Untouched);
        assert_eq!(sum.to_string(), "Nothing was written. The sum of the image differs.");
        let cut = failure(Step::Write, Cause::Updater("The USB cable was pulled.".into()));
        assert_eq!(cut.flash(), Flash::Partial);
        assert!(cut.to_string().ends_with("bootloader. The USB cable was pulled."));
        assert_eq!(failure(Step::Back, Cause::SumDiffers).flash(), Flash::Written);
    }

    #[test]
    fn a_second_try_that_wrote_nothing_leaves_half_an_image() {
        let again = Failure {
            before: Flash::Partial,
            ..failure(Step::Check, Cause::SumDiffers)
        };
        assert_eq!(again.flash(), Flash::Partial);
        assert!(again.to_string().starts_with("The image is not whole."));
    }

    #[test]
    fn only_a_denied_restart_was_never_sent() {
        let restart = |refused| failure(Step::Restart, Cause::Restart(refused));
        assert!(restart(CallError::Denied(None)).is_unsent());
        assert!(!restart(CallError::Api(Refusal(DfuError::Busy))).is_unsent());
        assert!(!failure(Step::Check, Cause::SumDiffers).is_unsent());
    }

    #[test]
    fn the_cause_is_kept() {
        let refused = failure(Step::Restart, Cause::Restart(CallError::Api(Refusal(DfuError::Busy))));
        let cause = refused.source().expect("a cause");
        assert_eq!(cause.to_string(), "Another update of this device is under way.");
    }
}
