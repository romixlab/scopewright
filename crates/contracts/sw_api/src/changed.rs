//! [DeviceChanged]: what a caller tells a person when a device's slot has another API than the request was built for.

use core::fmt;
use wire_weaver::call::Error;
use wire_weaver::slot::MountChanged;

/// A request was built for another API than the one in the device's slot now, so nothing was done.
///
/// It is the cause of an [Error], in place of the slot's own [MountChanged], whose text is for programmers. Who holds a
/// model of the device reads it anew before the next request, and never sends the refused one again by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceChanged {
    cause: MountChanged,
}

impl DeviceChanged {
    /// `error` in words for a person when a slot refused the request as one for another API; any other as it is.
    #[must_use]
    pub fn told(error: Error) -> Error {
        match MountChanged::of(&error).cloned() {
            Some(cause) => Error::new(error.kind(), Self { cause }),
            None => error,
        }
    }

    /// `error` in words: the plain sentence for such a refusal, its own text for any other.
    #[must_use]
    pub fn words(error: &Error) -> String {
        match MountChanged::of(error).cloned() {
            Some(cause) => Self { cause }.to_string(),
            None => error.to_string(),
        }
    }

    /// Whether `error` is such a refusal, told or as the slot made it.
    #[must_use]
    pub fn is_in(error: &Error) -> bool {
        MountChanged::of(error).is_some() || error.cause().is_some_and(|cause| cause.is::<Self>())
    }
}

impl fmt::Display for DeviceChanged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the device or its firmware changed since this was read: read it again")
    }
}

impl core::error::Error for DeviceChanged {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        Some(&self.cause)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire_weaver::call::ErrorKind;

    #[test]
    fn a_changed_slot_is_told_in_a_plain_sentence() {
        let refused = Error::from(MountChanged::new(None, None));
        assert!(DeviceChanged::is_in(&refused), "as the slot made it");
        let told = DeviceChanged::told(refused);
        assert!(DeviceChanged::is_in(&told), "and once it is told");
        assert_eq!(told.kind(), ErrorKind::Unavailable);
        assert_eq!(told.to_string(), "the device or its firmware changed since this was read: read it again");
    }

    #[test]
    fn another_error_stays_as_it_is() {
        let told = DeviceChanged::told(Error::new(ErrorKind::Unavailable, "nothing is mounted in the slot"));
        assert!(!DeviceChanged::is_in(&told));
        assert_eq!(told.to_string(), "nothing is mounted in the slot");
    }
}
