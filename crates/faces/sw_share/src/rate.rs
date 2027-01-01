//! How fast the guests of all links together are sent to, so that the person's own calls go on.

use core::time::Duration;
use exact_units::Bytes;
use std::sync::{Mutex, MutexGuard, PoisonError};
use sw_settings::ShareUpload;

/// The time a rate is given for.
pub(crate) const SECOND: Duration = Duration::from_secs(1);
/// How long nothing is held back while the upload is measured.
const PROBE_FOR: Duration = Duration::from_secs(2);
/// How often it is measured anew while guests read.
const PROBE_EVERY: Duration = Duration::from_secs(30);
/// The slowest rate, whatever was measured or set, in a second: below it a window would never fill.
const RATE_MIN: Bytes<u64> = Bytes::new(64 << 10);

/// Holds answers back to the upload set for all guests of all links together.
pub(crate) struct Upload(Mutex<State>);

struct State {
    set: ShareUpload,
    /// When what was admitted so far is sent.
    free_at: Duration,
    /// When the last measure began.
    probed_at: Option<Duration>,
    /// The rate found by the last measure, in a second.
    found: Option<Bytes<u64>>,
}

impl Upload {
    pub(crate) fn new(set: ShareUpload) -> Self {
        Self(Mutex::new(State { set, free_at: Duration::ZERO, probed_at: None, found: None }))
    }

    /// Sends by `set` from now on.
    pub(crate) fn set(&self, set: ShareUpload) {
        self.state().set = set;
    }

    /// How long an answer of `len`, asked for at `now`, waits before it is read and sent. `measure` tells how much the
    /// connections of all guests carry in a second, by their own estimate.
    pub(crate) fn admit(&self, now: Duration, len: Bytes<u64>, measure: impl FnOnce() -> Option<Bytes<u64>>) -> Duration {
        let mut state = self.state();
        let Some(rate) = state.rate(now, measure) else {
            return Duration::ZERO;
        };
        let begins = state.free_at.max(now);
        let lasts = u128::from(len.get()) * SECOND.as_nanos() / u128::from(rate.max(RATE_MIN).get());
        state.free_at = begins.saturating_add(Duration::from_nanos(u64::try_from(lasts).unwrap_or(u64::MAX)));
        begins.saturating_sub(now)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // times and a rate: whole whatever thread panicked
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    /// How much may go in a second at `now`; `None` while the upload is measured.
    fn rate(&mut self, now: Duration, measure: impl FnOnce() -> Option<Bytes<u64>>) -> Option<Bytes<u64>> {
        if let ShareUpload::BytesPerSecond(set) = self.set {
            return Some(set);
        }
        let since = self.probed_at.map(|at| now.saturating_sub(at));
        match since {
            Some(since) if since < PROBE_FOR => None,
            Some(since) if since < PROBE_EVERY => {
                if self.found.is_none() {
                    self.found = Some(measure().map_or(RATE_MIN, |all| all / 2));
                }
                self.found
            }
            _ => {
                (self.probed_at, self.found, self.free_at) = (Some(now), None, now);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PROBE_EVERY, PROBE_FOR, SECOND, Upload};
    use core::time::Duration;
    use exact_units::Bytes;
    use sw_settings::ShareUpload;

    const MIB: Bytes<u64> = Bytes::new(1 << 20);

    #[test]
    fn all_guests_together_get_the_rate_set() {
        let upload = Upload::new(ShareUpload::BytesPerSecond(MIB));
        let never = || unreachable!("a rate that is set is not measured");
        assert_eq!(upload.admit(SECOND, MIB, never), Duration::ZERO);
        assert_eq!(upload.admit(SECOND, MIB, never), SECOND, "the second waits for the first");
        assert_eq!(upload.admit(SECOND, MIB, never), 2 * SECOND);
        assert_eq!(upload.admit(10 * SECOND, MIB, never), Duration::ZERO, "a pause is not saved up");
        assert_eq!(upload.admit(10 * SECOND, MIB, never), SECOND);
    }

    #[test]
    fn half_of_the_upload_measured_is_used_and_it_is_measured_again() {
        let upload = Upload::new(ShareUpload::Half);
        let measured = || Some(Bytes::new(4 << 20));
        assert_eq!(upload.admit(SECOND, MIB, measured), Duration::ZERO, "nothing is held back while it is measured");
        assert_eq!(upload.admit(SECOND, MIB, measured), Duration::ZERO);
        let after = SECOND + PROBE_FOR;
        assert_eq!(upload.admit(after, MIB, measured), Duration::ZERO);
        assert_eq!(upload.admit(after, MIB, measured), SECOND / 2, "2 MiB of the 4 MiB in a second");
        let again = SECOND + PROBE_EVERY;
        assert_eq!(upload.admit(again, MIB, measured), Duration::ZERO);
        assert_eq!(upload.admit(again, MIB, measured), Duration::ZERO, "measured anew");
    }
}
