//! The loop's times as a plan for the demo project (SCR-13): when each scene begins, and over which stretch of the loop each
//! part of its tour goes on. The scripts that play the parts come with the app; this crate knows none of them.

use crate::director::{BITS, CAN_START, MARK, MARK_END, PWM_START, SCENES, SOUND_START};
use crate::project::Take;
use ww_si::Micros;

/// A part of the tour, which one script plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourPart {
    /// The view over scenes 1 and 2: along the word, then into one of its columns and back.
    Word,
    /// The mark on the column the view dives into.
    Mark,
    /// The view over scene 3.
    Sound,
    /// The view over scene 4.
    Pwm,
    /// The XY view of scene 4's outputs.
    Xy,
    /// The view over scene 5.
    Can,
}

/// Where a part goes on, into the loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TourStretch {
    /// The part.
    pub part: TourPart,
    /// When it begins.
    pub from: Micros<u32>,
    /// When it ends.
    pub to: Micros<u32>,
}

/// The parts of the tour, by when they begin.
pub const TOUR: [TourStretch; 6] = [
    stretch(TourPart::Word, Micros::new(0), SOUND_START),
    stretch(TourPart::Mark, Micros::new(BITS.get() - MARK.get()), Micros::new(BITS.get() + MARK_END.get())),
    stretch(TourPart::Sound, SOUND_START, PWM_START),
    stretch(TourPart::Pwm, PWM_START, CAN_START),
    stretch(TourPart::Xy, PWM_START, CAN_START),
    stretch(TourPart::Can, CAN_START, SCENES),
];

const fn stretch(part: TourPart, from: Micros<u32>, to: Micros<u32>) -> TourStretch {
    TourStretch { part, from, to }
}

/// When the scene of `take` begins, into the loop.
#[must_use]
pub const fn scene_start(take: Take) -> Micros<u32> {
    match take {
        Take::Bits => Micros::new(0),
        Take::Sound => SOUND_START,
        Take::Pwm => PWM_START,
        Take::Can => CAN_START,
    }
}

#[cfg(test)]
mod tests {
    use super::{TOUR, TourPart, scene_start};
    use crate::project::Take;

    #[test]
    fn the_parts_lie_at_the_times_of_the_loop() {
        let told = TOUR.map(|part| (part.part, part.from.get() / 1_000, part.to.get() / 1_000));
        let expected = [
            (TourPart::Word, 0, 17_000),
            (TourPart::Mark, 7_500, 11_400),
            (TourPart::Sound, 17_000, 29_000),
            (TourPart::Pwm, 29_000, 42_000),
            (TourPart::Xy, 29_000, 42_000),
            (TourPart::Can, 42_000, 57_000),
        ];
        assert_eq!(told, expected);
    }

    #[test]
    fn a_scene_ends_before_the_next_begins() {
        for pair in Take::ALL.windows(2) {
            let end = i64::from(scene_start(pair[0]).get()) * 1_000 + pair[0].span().end().0;
            assert!(end < i64::from(scene_start(pair[1]).get()) * 1_000, "{pair:?}");
        }
    }
}
