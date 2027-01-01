//! Where an input is among the items that came late to its track: those the store keeps beside the run.

use sw_capture::eventfull_store::Late;

/// The place of an input among the late items of its track, which go by their rank in the order of their starts.
#[derive(Default)]
pub(crate) struct LatePlace {
    /// The rank of the next one to read.
    pub(crate) next: u64,
    /// How many could be read at the last look.
    pub(crate) end: u64,
    /// Those that do not read, as they were told.
    unreadable: u64,
    /// The start of the last item read of the track, as the run counts, and how many late ones with that start are read.
    reached: Option<(i64, u64)>,
    /// Some are on another PC still.
    is_away: bool,
}

impl LatePlace {
    /// Looks at the late items as they are now, and moves past those that start before what is read: how many of them, and of
    /// those that do not read, are lost since the last look.
    pub(crate) fn look(&mut self, late: Option<&Late>) -> u64 {
        let Some(late) = late else { return 0 };
        self.end = late.len();
        self.is_away = late.is_away();
        if self.is_away {
            return 0;
        }
        let passed = self.reached.map_or(0, |(start, same)| late.rank_from(start).saturating_add(same));
        let passed = passed.clamp(self.next, self.end.max(self.next));
        let behind = passed.saturating_sub(self.next);
        self.next = passed;
        let unreadable = late.count().saturating_sub(self.end.max(self.next));
        let refused = unreadable.saturating_sub(self.unreadable);
        self.unreadable = self.unreadable.max(unreadable);
        behind.saturating_add(refused)
    }

    /// Whether the next ones are on another PC still: an item read before they come would put them out of turn.
    pub(crate) const fn is_away(&self) -> bool {
        self.is_away
    }

    /// Notes that the input read an item that starts at `start`, as the run counts: the late one of rank `late`, or one of
    /// the run's own.
    pub(crate) fn passed(&mut self, start: i64, late: Option<u64>) {
        let same = self.reached.filter(|(reached, _)| *reached == start).map_or(0, |(_, same)| same);
        self.reached = Some((start, same.saturating_add(u64::from(late.is_some()))));
        if let Some(rank) = late {
            self.next = rank.saturating_add(1);
        }
    }

    /// Whether every one that could be read at the last look is.
    pub(crate) const fn is_read(&self) -> bool {
        self.next >= self.end && !self.is_away
    }
}
