//! Decoders written as scripts, as the host knows them (DEC-6): their ids, and what ends one at its next step.
//!
//! A script decodes on a thread of the app that nobody can end from outside. So it asks a [Halt] as it goes on, which
//! the host sets when the decoder is detached, its job is cancelled or its text changed.

use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use sw_decode_api::DecoderKind;

/// What the id of a script's decoder starts with, before the script's number: `script:7`.
const ID: &str = "script:";

/// The id of the decoder that script `number` is.
pub fn script_id(number: u32) -> String {
    format!("{ID}{number}")
}

/// The number of the script whose decoder has `id`; `None` for a decoder of another kind.
pub fn script_of(id: &str) -> Option<u32> {
    let number = id.strip_prefix(ID)?;
    // one spelling for each: neither "+7" nor "007"
    number.parse().ok().filter(|parsed: &u32| parsed.to_string() == number)
}

/// `kind`, made from script `number`, with the id and the `name` the app knows that script by.
pub fn as_script(mut kind: DecoderKind, number: u32, name: &str) -> DecoderKind {
    kind.about.id = Cow::Owned(script_id(number));
    kind.about.name = Cow::Owned(name.to_owned());
    kind
}

/// Why a script's decoder is to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It is detached, or its session is gone. Nothing takes this back.
    Detached,
    /// Its text changed.
    Changed,
    /// The pass it runs is to stop: its job was cancelled, or the project moved.
    Stopped,
}

impl Why {
    const fn bit(self) -> u8 {
        match self {
            Self::Detached => 1,
            Self::Changed => 2,
            Self::Stopped => 4,
        }
    }
}

/// Ends the decoder of an attachment at its next step; every clone is the same one.
#[derive(Debug, Clone, Default)]
pub struct Halt(Arc<AtomicU8>);

impl Halt {
    /// Asks the decoder to end because of `why`.
    pub fn ask(&self, why: Why) {
        self.0.fetch_or(why.bit(), Ordering::Release);
    }

    /// Whether it was asked to end because of `why`.
    pub fn is_asked(&self, why: Why) -> bool {
        self.0.load(Ordering::Acquire) & why.bit() != 0
    }

    /// Whether it was asked to end at all.
    pub fn is_any(&self) -> bool {
        self.0.load(Ordering::Acquire) != 0
    }

    /// Takes back that it is to end because of `why`; whether it was asked to.
    pub fn take(&self, why: Why) -> bool {
        self.0.fetch_and(!why.bit(), Ordering::AcqRel) & why.bit() != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_has_one_id() {
        assert_eq!(script_id(7), "script:7");
        assert_eq!(script_of("script:7"), Some(7));
        for other in [
            "usb-pd",
            "script:",
            "script:gps",
            "script:07",
            "script:+7",
            "script:-1",
            "script:4294967296",
        ] {
            assert_eq!(script_of(other), None, "{other}");
        }
    }

    #[test]
    fn a_halt_ends_every_clone_until_its_reason_is_taken() {
        let halt = Halt::default();
        let seen = halt.clone();
        assert!(!seen.is_any());
        halt.ask(Why::Changed);
        halt.ask(Why::Detached);
        assert!(seen.is_asked(Why::Changed) && seen.is_asked(Why::Detached) && !seen.is_asked(Why::Stopped));
        assert!(seen.take(Why::Changed), "it was asked");
        assert!(!seen.take(Why::Changed), "it is taken once");
        assert!(halt.is_any(), "still detached");
    }
}
