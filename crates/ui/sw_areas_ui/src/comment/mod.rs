//! The comment on an area away from the timeline (TL-364): the [Composer] beside the drawing, which proposes a time and
//! asks for it, and the [Card] of what a comment on an area is about.

mod card;
mod cards;
mod composer;
mod followed;

pub use card::{Ask, Card, Stand};
pub use cards::{Cards, Tiles, source_of, use_tiles};
pub use composer::Composer;
pub use followed::{Followed, followed, tell_followed};

use sw_api_types::{SessionTime, TimeFrom};

/// Nanoseconds in a millisecond.
const MILLI: u64 = 1_000_000;

/// Where the proposed time comes from, as the composer says it.
pub fn said(from: TimeFrom) -> &'static str {
    match from {
        TimeFrom::Drawing => "from the part of the timeline you drew over",
        TimeFrom::Told => "from the rows you drew around",
        TimeFrom::Cursor => "where the cursor stands",
        TimeFrom::Shown => "the middle of what the timeline shows",
        TimeFrom::Picked => "as you picked it",
        TimeFrom::Unknown(_) => "",
    }
}

/// `at` in seconds to the millisecond, as the composer's button has it: "12.480 s".
pub fn seconds(at: SessionTime) -> String {
    let nanos = at.raw();
    let millis = (nanos.unsigned_abs() + MILLI / 2) / MILLI;
    let sign = if nanos < 0 && millis > 0 { "-" } else { "" };
    format!("{sign}{}.{:03} s", millis / 1000, millis % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::ww_si::Nanos;

    #[test]
    fn a_time_is_told_to_the_millisecond() {
        let told = |nanos| seconds(SessionTime::new(Nanos::new(nanos)));
        assert_eq!(told(12_480_000_000), "12.480 s");
        assert_eq!(told(12_480_499_999), "12.480 s");
        assert_eq!(told(999_500_000), "1.000 s");
        assert_eq!(told(-1_500_000_000), "-1.500 s");
        assert_eq!(told(-1), "0.000 s", "no minus before a zero");
        assert_eq!(told(i64::MIN), "-9223372036.855 s");
    }
}
