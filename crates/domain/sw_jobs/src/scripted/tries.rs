//! How often a script is called over an input that is recorded: at most once a second, and less often while it fails.

use ww_si::Nanos;

/// The least time between two calls.
const PAUSE: Nanos<i64> = Nanos::new(1_000_000_000);
/// Most times the pause doubles: a script that keeps failing is called about twice a minute.
const DOUBLED_MAX: u32 = 5;

/// The calls that failed since the last one that gave a result.
#[derive(Debug, Default)]
pub(super) struct Tries {
    failed: u32,
}

impl Tries {
    /// The least time from the start of the next call to the one after it: twice as long after each that failed.
    pub(super) fn pause(&self) -> Nanos<i64> {
        Nanos::new(PAUSE.get() << self.failed.min(DOUBLED_MAX))
    }

    /// Notes a call that failed.
    pub(super) fn failed(&mut self) {
        self.failed = self.failed.saturating_add(1);
    }

    /// Notes a call that gave a result.
    pub(super) fn worked(&mut self) {
        self.failed = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pause_doubles_up_to_half_a_minute_and_starts_over_with_a_result() {
        let mut tries = Tries::default();
        let mut pauses = Vec::new();
        for _ in 0..8 {
            pauses.push(tries.pause().get() / 1_000_000_000);
            tries.failed();
        }
        assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 32, 32], "in seconds");
        tries.worked();
        assert_eq!(tries.pause(), PAUSE, "a result came");
    }
}
