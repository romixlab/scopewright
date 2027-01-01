//! The colour a session takes when its project opens with none of its own (PLAT-8).

use sw_session_api::PROJECT_COLOURS_MAX;
use ww_si::Index;
use ww_si::units::Entry;

/// The first index of `0..PROJECT_COLOURS_MAX` that `used` holds the fewest times, lowest first: the default for
/// a session opened while the sessions already open hold `used`.
pub(crate) fn default_colour(used: &[Index<Entry, u8>]) -> Index<Entry, u8> {
    (0..PROJECT_COLOURS_MAX.get())
        .map(Index::new)
        .min_by_key(|index| used.iter().filter(|held| *held == index).count())
        .unwrap_or(Index::new(0))
}

#[cfg(test)]
mod tests {
    use super::default_colour;
    use ww_si::Index;

    #[test]
    fn the_default_is_the_least_used_colour_lowest_first() {
        let of = |used: &[u8]| default_colour(&used.iter().copied().map(Index::new).collect::<Vec<_>>()).get();
        assert_eq!(of(&[]), 0);
        assert_eq!(of(&[0]), 1);
        assert_eq!(of(&[1, 0]), 2);
        assert_eq!(of(&[0, 0, 1, 2, 3, 4]), 1, "every colour used, the least used and lowest");
    }
}
