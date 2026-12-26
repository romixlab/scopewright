//! The gaps of a take, added up as they come: the card keeps its last marks only, and a long take may have more.

use eventfull_audio_in::{EventOwned, TakeOwned};
use ww_si::Count;
use ww_si::units::{Event, Frame, Item};

/// How many gaps a take has and what they lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gaps {
    /// How many.
    pub count: Count<Event, u32>,
    /// The frames all of them lost; a gap of unknown length counts none.
    pub lost: Count<Frame, u64>,
    /// The frames of the take before the last one: where it starts.
    pub last: Option<Count<Frame, u64>>,
}

impl Default for Gaps {
    fn default() -> Self {
        Self { count: Count::new(0), lost: Count::new(0), last: None }
    }
}

impl Gaps {
    /// Those among `events`, each with the frames before it.
    #[must_use]
    pub fn of<'e>(events: impl Iterator<Item = (Count<Frame, u64>, &'e EventOwned)>) -> Self {
        let mut gaps = Self::default();
        for (at, event) in events {
            gaps.add(at, event);
        }
        gaps
    }

    /// Adds `event`, which came after `at` frames, when it is a gap. A stall, in which nothing came, is one too: how much
    /// it lost is told by the gap at its end, which is the same one.
    fn add(&mut self, at: Count<Frame, u64>, event: &EventOwned) {
        let lost = match event {
            EventOwned::Discontinuity { lost, .. } => lost.unwrap_or(Count::new(0)),
            EventOwned::Overrun { frames, .. } => *frames,
            EventOwned::Stalled { .. } => Count::new(0),
            _ => return,
        };
        if self.last != Some(at) {
            self.count = Count::new(self.count.get().saturating_add(1));
            self.last = Some(at);
        }
        self.lost = Count::new(self.lost.get().saturating_add(lost.get()));
    }
}

/// The gaps of a take that runs, from what is told of it at each of its marks.
#[derive(Debug, Clone, Copy)]
pub struct Tally {
    /// Which take it is.
    pub number: Count<Item, u32>,
    /// The marks added up so far, those the card let go counted.
    seen: Count<Item, u64>,
    /// Whether it is on other tracks than the take before.
    pub apart: bool,
    /// Its gaps so far.
    pub gaps: Gaps,
}

impl Tally {
    /// Of take `number` before its first mark; `apart` when it is on other tracks than the take before.
    #[must_use]
    pub fn new(number: Count<Item, u32>, apart: bool) -> Self {
        Self { number, apart, seen: Count::new(0), gaps: Gaps::default() }
    }

    /// Adds the marks of `take` that came since it was told last.
    pub fn hear(&mut self, take: &TakeOwned) {
        let dropped = take.marks_dropped.get();
        let known = usize::try_from(self.seen.get().saturating_sub(dropped)).unwrap_or(usize::MAX);
        for mark in take.marks.iter().skip(known) {
            self.gaps.add(mark.at, &mark.event);
        }
        self.seen = Count::new(dropped.saturating_add(take.marks.len() as u64));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_audio_in::TAKE_MARKS_MAX;
    use ww_si::Nanos;
    use ww_si::exact_units::Index;

    fn gap(at: u64, lost: u64) -> EventOwned {
        EventOwned::Discontinuity { at: Index::new(at), lost: Some(Count::new(lost)), flagged: true }
    }

    #[test]
    fn a_stall_is_a_gap_and_one_with_the_loss_at_its_end() {
        let stall = EventOwned::Stalled { waited: Nanos::new(30_000_000) };
        let lost = gap(0, 480);
        let started = EventOwned::Started { at: Nanos::new(0) };
        // the first stall lasts for two waits and loses frames, the second loses none
        let events = [(0, &started), (1_000, &stall), (1_000, &stall), (1_000, &lost), (9_000, &stall)];

        let gaps = Gaps::of(events.into_iter().map(|(at, event)| (Count::new(at), event)));

        assert_eq!((gaps.count, gaps.lost), (Count::new(2), Count::new(480)));
        assert_eq!(gaps.last, Some(Count::new(9_000)));
    }

    #[test]
    fn gaps_whose_marks_the_card_let_go_still_count() {
        let mut take = TakeOwned::new(Count::new(1));
        let mut tally = Tally::new(take.number, false);
        let marks = TAKE_MARKS_MAX as u64 + 40;

        for nth in 1..=marks {
            take.mark(Count::new(nth * 1_000), &gap(nth * 1_000, 10));
            tally.hear(&take);
            // told again as the take grows, with no new mark
            tally.hear(&take);
        }

        assert_eq!(take.marks_dropped, Count::new(40), "the card keeps its last marks only");
        assert_eq!((u64::from(tally.gaps.count.get()), tally.gaps.lost.get()), (marks, marks * 10));
        assert_eq!(tally.gaps.last, Some(Count::new(marks * 1_000)));
    }
}
