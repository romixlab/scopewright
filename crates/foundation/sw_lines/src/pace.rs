//! How fast a clock usually runs, told from its pulses though some are noise.

/// Fewest pulses the usual one is told from.
pub(crate) const PULSES_MIN: usize = 8;
/// How many times longer a pulse is than the next shorter one where another kind of pulses begins.
const KIND_STEP: i64 = 4;

/// The usual length of `pulses`, which it sorts; `None` for too few of them.
///
/// Pulses fall into kinds of about one length: noise, half periods, pauses. A line that rings once at each edge has two
/// short pulses for each half period, and pauses are few: so the longest kind that a quarter of the pulses are of is that of
/// the half periods. Noise cuts some of these in two, so three quarters of the way to the longest is taken, not the middle.
pub(crate) fn usual(pulses: &mut [i64]) -> Option<i64> {
    if pulses.len() < PULSES_MIN {
        return None;
    }
    pulses.sort_unstable();
    let is_same_kind = |shorter: &i64, longer: &i64| *longer < shorter.max(&1).saturating_mul(KIND_STEP);
    let kinds = pulses.chunk_by(is_same_kind);
    let kind = kinds.rev().find(|kind| kind.len() * 4 >= pulses.len())?;
    kind.get(kind.len() * 3 / 4).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn pauses_and_ringing_are_not_the_usual_pulse() {
        let mut pulses: Vec<i64> = [100, 100, 99, 98].repeat(4);
        pulses.push(9_000);
        assert_eq!(usual(&mut pulses), Some(100));
        // two short ones for each
        pulses.extend([3].repeat(32));
        assert_eq!(usual(&mut pulses), Some(100));
    }

    #[test]
    fn a_clock_that_is_mostly_low_has_one_kind() {
        assert_eq!(usual(&mut [10, 30].repeat(8)), Some(30));
    }

    #[test]
    fn few_pulses_tell_nothing() {
        assert_eq!(usual(&mut [10; 7]), None);
    }
}
