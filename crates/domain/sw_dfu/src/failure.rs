//! Where an update stopped, why, what it left in the flash and what gets the device back.

use std::error::Error as StdError;
use std::fmt;
use wire_weaver::call::Source;
use ww_firmware_info::VersionOwned;

use crate::version_text;

/// The steps of an update, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    /// The release is fetched; its signature, its version and the board are checked.
    Check,
    /// The device restarts into its bootloader.
    Restart,
    /// The image goes into the flash and is read back.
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

impl Flash {
    /// What is left, in a sentence or two.
    pub fn text(self) -> &'static str {
        match self {
            Self::Untouched => "Nothing was written.",
            Self::Partial => "The image is not whole. The device waits in its bootloader.",
            Self::Written => "The image is written, but the new firmware is not confirmed.",
        }
    }
}

/// Why a step failed.
#[derive(Debug)]
pub enum Cause {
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
    /// The step that failed.
    pub step: Step,
    /// Why it failed.
    pub cause: Cause,
    /// What was in the flash before it: [Flash::Partial] when it was to finish an update that broke.
    pub before: Flash,
}

/// A failure in words, as the session tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    /// The step that failed.
    pub step: Step,
    /// What is in the flash.
    pub flash: Flash,
    /// Why it failed.
    pub why: String,
    /// What gets the device back.
    pub next: String,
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

    /// What gets the device back.
    pub fn next(&self) -> &'static str {
        match (self.step, self.flash()) {
            (_, Flash::Partial) => {
                "Plug it in and try again: the update goes on from the bootloader. If it is not found there, hold its boot button while you plug it in."
            }
            (Step::Restart, _) => {
                "Unplug it and plug it in again, then try again: the old firmware starts, or the update goes on from the bootloader. If neither is found, hold its boot button while you plug it in."
            }
            (_, Flash::Written) => "Unplug it and plug it in again: the new firmware starts.",
            (_, Flash::Untouched) => "It keeps its old firmware. Plug it in if it is unplugged, then try again.",
        }
    }

    /// The failure in words.
    pub fn stopped(&self) -> Stopped {
        Stopped {
            step: self.step,
            flash: self.flash(),
            why: self.cause.to_string(),
            next: self.next().to_owned(),
        }
    }
}

impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
            Self::OtherVersion { .. } => None,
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
        write!(f, "{} {}", self.flash().text(), self.cause)
    }
}

impl StdError for Failure {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(&self.cause)
    }
}

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.flash.text(), self.why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PULLED: &str = "The USB cable was pulled.";

    fn failure(step: Step, before: Flash) -> Failure {
        Failure { step, cause: Cause::Updater(PULLED.into()), before }
    }

    #[test]
    fn a_failure_says_what_it_left_and_what_gets_the_device_back() {
        let cases = [
            (Step::Check, Flash::Untouched, "Nothing was written.", "It keeps its old firmware."),
            (Step::Restart, Flash::Untouched, "Nothing was written.", "the old firmware starts"),
            (Step::Write, Flash::Partial, "The image is not whole.", "goes on from the bootloader"),
            (Step::Back, Flash::Written, "The image is written", "the new firmware starts"),
        ];
        for (step, flash, left, next) in cases {
            let failure = failure(step, Flash::Untouched);
            assert_eq!(failure.flash(), flash, "{step:?}");
            assert!(failure.to_string().starts_with(left), "{step:?}: {failure}");
            assert!(failure.to_string().ends_with(PULLED), "{step:?}: {failure}");
            assert!(failure.next().contains(next), "{step:?}: {}", failure.next());
            assert_eq!(failure.stopped().to_string(), failure.to_string(), "{step:?}");
        }
    }

    #[test]
    fn a_second_try_that_wrote_nothing_leaves_half_an_image() {
        for step in [Step::Check, Step::Restart] {
            let again = failure(step, Flash::Partial);
            assert_eq!(again.flash(), Flash::Partial);
            assert!(again.to_string().starts_with("The image is not whole."));
            assert!(again.next().contains("from the bootloader"));
        }
    }

    #[test]
    fn the_cause_is_kept() {
        let failure = failure(Step::Check, Flash::Untouched);
        assert_eq!(failure.source().expect("a cause").to_string(), PULLED);
    }
}
