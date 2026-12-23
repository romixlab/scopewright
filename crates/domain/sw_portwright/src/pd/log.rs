//! The PD messages on the plug since the device came, with their times from then on.

use portwright_api::{PdEventOwned, PdPort, PdRecordOwned};
use std::collections::VecDeque;
use ww_si::units::Item;
use ww_si::{Count, Second};

/// Most entries kept: a device that keeps talking loses the oldest.
const ENTRIES_MAX: usize = 256;

/// One line of the log.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// A message or an event.
    Message(Message),
    /// So many messages were lost on their way from the dongle, here.
    Lost(Count<Item, u64>),
}

/// One message or event on the plug.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// How long after the first one it came; `None` when the device's times do not compare.
    pub since: Option<Second>,
    /// What happened.
    pub event: PdEventOwned,
}

/// The messages on the plug since the device came, or since the log was opened with a device there already. A device
/// that comes anew starts it anew.
#[derive(Debug, Clone, Default)]
pub struct PdLog {
    entries: VecDeque<Entry>,
    /// The device's time of the first message.
    start: Option<Second>,
    has_vbus: bool,
    is_cut: bool,
    has_arrival: bool,
}

impl PdLog {
    /// Adds `record` when it is of the plug.
    pub(super) fn push(&mut self, record: PdRecordOwned) {
        if record.port != PdPort::Plug {
            return;
        }
        match &record.event {
            PdEventOwned::Attached { .. } => *self = Self { has_arrival: true, ..Self::default() },
            PdEventOwned::Detached => self.has_vbus = false,
            PdEventOwned::Vbus { on } => self.has_vbus = *on,
            _ => {}
        }
        let start = *self.start.get_or_insert(record.time);
        // the device counts 32-bit microseconds, which start again every 71.6 minutes
        let since = record.time.wrapping_sub(&start);
        self.add(Entry::Message(Message { since, event: record.event }));
    }

    /// Notes that `items` messages were lost after the last one.
    pub(super) fn lost(&mut self, items: Count<Item, u64>) {
        self.add(Entry::Lost(items));
    }

    fn add(&mut self, entry: Entry) {
        self.entries.push_back(entry);
        if self.entries.len() > ENTRIES_MAX {
            self.entries.pop_front();
            self.is_cut = true;
        }
    }

    /// The entries, oldest first.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    /// Whether there is no entry yet.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether the oldest entries were dropped to make room.
    pub fn is_cut(&self) -> bool {
        self.is_cut
    }

    /// Whether it goes back to when the device came; without that, earlier messages were not seen.
    pub fn has_arrival(&self) -> bool {
        self.has_arrival
    }

    /// Whether the source said that it switched plug VBUS on, and not off since.
    pub fn has_vbus(&self) -> bool {
        self.has_vbus
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::{CcPolarity, PdSop};
    use wire_weaver::prelude::MaxLen;
    use ww_si::Micros;

    const ATTACHED: PdEventOwned = PdEventOwned::Attached { cc: CcPolarity::Cc1 };

    fn record(at: Micros<u32>, event: PdEventOwned) -> PdRecordOwned {
        PdRecordOwned { time: Second::micro(at.get()), port: PdPort::Plug, event }
    }

    fn received(byte: u8) -> PdEventOwned {
        PdEventOwned::Rx {
            sop: PdSop::Sop,
            bytes: MaxLen::new(vec![byte]).expect("one byte fits"),
        }
    }

    #[test]
    fn times_count_from_the_device_on_also_when_the_clock_starts_again() {
        let mut log = PdLog::default();
        log.push(record(Micros::new(u32::MAX), ATTACHED));
        log.push(record(Micros::new(1_499), received(1)));
        let first = Message { since: Some(Second::micro(0_u32)), event: ATTACHED };
        let second = Message { since: Some(Second::micro(1_500_u32)), event: received(1) };
        assert!(log.entries().eq(&[Entry::Message(first), Entry::Message(second)]));
    }

    #[test]
    fn a_device_that_comes_starts_the_log_anew() {
        let mut log = PdLog::default();
        log.push(record(Micros::new(10), ATTACHED));
        log.push(record(Micros::new(20), PdEventOwned::Vbus { on: true }));
        assert!(log.has_vbus());
        log.push(record(Micros::new(30), ATTACHED));
        assert!(!log.has_vbus());
        assert_eq!(log.entries().count(), 1);
    }

    #[test]
    fn a_log_opened_late_does_not_go_back_to_the_arrival() {
        let mut log = PdLog::default();
        log.push(record(Micros::new(10), received(1)));
        assert!(!log.has_arrival());
        log.push(record(Micros::new(20), ATTACHED));
        assert!(log.has_arrival());
    }

    #[test]
    fn lost_messages_keep_their_place() {
        let mut log = PdLog::default();
        log.push(record(Micros::new(10), ATTACHED));
        log.lost(Count::new(3));
        log.push(record(Micros::new(20), received(1)));
        assert_eq!(log.entries().nth(1), Some(&Entry::Lost(Count::new(3))));
        assert_eq!(log.entries().count(), 3);
    }

    #[test]
    fn the_receptacles_messages_are_not_the_plugs() {
        let mut log = PdLog::default();
        log.push(PdRecordOwned { port: PdPort::Host, ..record(Micros::new(10), received(1)) });
        assert!(log.is_empty());
    }

    #[test]
    fn the_oldest_messages_make_room() {
        let mut log = PdLog::default();
        for _ in 0..ENTRIES_MAX {
            log.push(record(Micros::new(1), received(1)));
        }
        assert!(!log.is_cut());
        log.push(record(Micros::new(2), received(2)));
        assert!(log.is_cut());
        assert_eq!(log.entries().count(), ENTRIES_MAX);
        let last = Message { since: Some(Second::micro(1_u32)), event: received(2) };
        assert_eq!(log.entries().last(), Some(&Entry::Message(last)));
    }
}
