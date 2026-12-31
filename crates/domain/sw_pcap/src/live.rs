//! The packets of a capture that still runs, as the items a file of it would give.

use crate::queue::item;
use crate::{Interface, PcapError, Reader, Step, module};
use core::time::Duration;
use std::collections::BTreeMap;
use sw_net_items::FrameNumber;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// How long packets of several interfaces wait for older ones of another: each interface hands over blocks of its own.
pub const HOLD: Duration = Duration::from_millis(100);
/// Most packets that wait.
const HELD_MAX: usize = 65_536;
/// Most bytes of them.
const HELD_BYTES_MAX: u64 = 16 << 20;

/// A packet whose turn it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePacket {
    /// When it came, UTC since the Unix epoch, as the capture says it. It lies before that of the packet given last only where
    /// it came more than [HOLD] late, or the clock of the PC was set back.
    pub at: Nanos<i64>,
    /// It as an item of the frames track.
    pub item: Vec<u8>,
    /// The packets the capture lost before it, on its interface.
    pub lost: Count<Item, u64>,
}

/// Reads a capture as it is written, and gives its packets in the order of their times.
///
/// What it holds is limited: packets wait at most twice [HOLD], and only where the capture has several interfaces.
#[derive(Debug, Default)]
pub struct Live {
    reader: Reader,
    held: BTreeMap<(Nanos<i64>, FrameNumber), LivePacket>,
    held_bytes: Bytes<u64>,
    /// Packets read so far.
    count: Count<Item, u64>,
    /// The time of the packet read last, for one that has none.
    before: Option<Nanos<i64>>,
    /// Up to which time packets are due once [HOLD] is over, and since when that is waited for.
    waits: Option<(Duration, Nanos<i64>)>,
    /// The interfaces given so far.
    told: usize,
    /// The lost packets given with a packet.
    lost: Count<Item, u64>,
}

/// The bytes of `item`, whose length fits as memory holds it.
fn size(item: &[u8]) -> u64 {
    u64::try_from(item.len()).unwrap_or(u64::MAX)
}

impl Live {
    /// Takes the next bytes of the capture, cut anywhere.
    ///
    /// # Errors
    ///
    /// They are no capture, or are damaged. The packets before it stand.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), PcapError> {
        self.reader.feed(bytes);
        while let Step::Packet(packet) = self.reader.step()? {
            self.count = Count::new(self.count.get().saturating_add(1));
            let Ok(number) = FrameNumber::try_new(self.count.get()) else {
                continue;
            };
            let at = packet.time.or(self.before).unwrap_or(Nanos::new(0));
            let lost = packet.lost.unwrap_or(Count::new(0));
            let item = item(number, &packet);
            self.before = Some(at);
            self.held_bytes = Bytes::new(self.held_bytes.get().saturating_add(size(&item)));
            self.held.insert((at, number), LivePacket { at, item, lost });
        }
        Ok(())
    }

    /// The next packet that is due at `now`, a time that never goes back; `None` where none is.
    pub fn take(&mut self, now: Duration) -> Option<LivePacket> {
        let is_full = self.held.len() > HELD_MAX || self.held_bytes.get() > HELD_BYTES_MAX;
        // the packets of one interface come in their order
        if !is_full && self.reader.interfaces().len() > 1 && !self.is_due(now) {
            return None;
        }
        self.take_next()
    }

    /// The next packet, due or not: for a capture that is over.
    pub fn take_next(&mut self) -> Option<LivePacket> {
        let (_, packet) = self.held.pop_first()?;
        self.held_bytes = Bytes::new(self.held_bytes.get().saturating_sub(size(&packet.item)));
        self.lost = Count::new(self.lost.get().saturating_add(packet.lost.get()));
        Some(packet)
    }

    /// Whether the first packet held waited long enough at `now`.
    fn is_due(&mut self, now: Duration) -> bool {
        let Some(((first, _), _)) = self.held.first_key_value() else {
            self.waits = None;
            return false;
        };
        let is_over = |(since, _): &(Duration, Nanos<i64>)| now.saturating_sub(*since) >= HOLD;
        if let Some((_, until)) = self.waits.filter(is_over) {
            if *first <= until {
                return true;
            }
            self.waits = None;
        }
        if self.waits.is_none() {
            let newest = self.held.last_key_value().map(|((at, _), _)| *at);
            self.waits = newest.map(|newest| (now, newest));
        }
        false
    }

    /// When [take](Self::take) has a packet at the latest, where one waits.
    pub fn due_at(&self) -> Option<Duration> {
        let (since, _) = self.waits.filter(|_| !self.held.is_empty())?;
        Some(since.saturating_add(HOLD))
    }

    /// The interfaces told of since the last call, each as an item of the interfaces track.
    pub fn interfaces(&mut self) -> Vec<Vec<u8>> {
        let all = self.reader.interfaces();
        let new = all.get(self.told..).unwrap_or_default();
        let numbers = (self.told..).map(|number| u32::try_from(number).unwrap_or(u32::MAX));
        let items = numbers.zip(new).map(|(number, interface)| module::item(number, interface)).collect();
        self.told = all.len();
        items
    }

    /// The packets the capture lost of which no packet given so far tells: those after the last one of an interface.
    pub fn lost_since(&self) -> Count<Item, u64> {
        let all = self
            .reader
            .interfaces()
            .iter()
            .map(|interface: &Interface| interface.lost.get())
            .fold(0, u64::saturating_add);
        Count::new(all.saturating_sub(self.lost.get()))
    }

    /// Whether nothing of a packet or a block is left over: false for a capture that broke off within one.
    ///
    /// # Errors
    ///
    /// Why it does not end here.
    pub fn end(&mut self) -> Result<(), PcapError> {
        self.reader.end();
        self.feed(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::{HOLD, Live};
    use core::time::Duration;
    use sw_net_items::{FrameOwned, InterfaceOwned};
    use ww_api::prelude::DeserializeShrinkWrapOwned as _;

    fn bytes(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_be_bytes()).collect()
    }

    /// A section with `interfaces` whose times count seconds.
    fn begun(interfaces: usize) -> Vec<u8> {
        let mut file = bytes(&[0x0a0d_0d0a, 28, 0x1a2b_3c4d, 0x0001_0000, u32::MAX, u32::MAX, 28]);
        for _ in 0..interfaces {
            file.extend(bytes(&[1, 28, 0x0001_0000, 0, 0x0009_0001, 0, 28]));
        }
        file
    }

    /// A packet of one byte on `interface` at `second`.
    fn packet(interface: u32, second: u32) -> Vec<u8> {
        bytes(&[6, 36, interface, 0, second, 1, 1, 0, 36])
    }

    /// The seconds of the packets due at `now`.
    fn due(live: &mut Live, now: Duration) -> Vec<i64> {
        core::iter::from_fn(|| live.take(now)).map(|packet| packet.at.get() / 1_000_000_000).collect()
    }

    #[test]
    fn one_interface_waits_for_nothing() {
        let mut live = Live::default();
        let file = [begun(1), packet(0, 3), packet(0, 4)].concat();
        // cut within a block
        live.feed(&file[..70]).expect("it reads");
        assert_eq!(due(&mut live, Duration::ZERO), Vec::<i64>::new());
        live.feed(&file[70..]).expect("it reads");
        assert_eq!(due(&mut live, Duration::ZERO), [3, 4]);
        assert_eq!(live.due_at(), None);
        live.end().expect("it is whole");
    }

    #[test]
    fn packets_of_several_interfaces_wait_for_older_ones_and_no_longer_than_twice_the_hold() {
        let mut live = Live::default();
        live.feed(&[begun(2), packet(0, 5)].concat()).expect("it reads");
        assert_eq!(due(&mut live, Duration::ZERO), Vec::<i64>::new(), "an older one may come");
        assert_eq!(live.due_at(), Some(HOLD));
        live.feed(&[packet(1, 4), packet(0, 6)].concat()).expect("it reads");
        assert_eq!(due(&mut live, HOLD), [4, 5], "6 came after the wait began");
        assert_eq!(due(&mut live, HOLD * 2), [6]);
    }

    #[test]
    fn items_are_those_of_a_file() {
        let mut live = Live::default();
        live.feed(&[begun(1), packet(0, 3), packet(0, 3)].concat()).expect("it reads");
        let frames: Vec<_> = core::iter::from_fn(|| live.take_next()).collect();
        let frames: Vec<_> = frames
            .iter()
            .map(|packet| FrameOwned::from_ww_bytes_owned(&packet.item).expect("a frame"))
            .collect();
        assert_eq!(frames.iter().map(|frame| frame.number.get()).collect::<Vec<_>>(), [1, 2]);
        let interfaces = live.interfaces();
        assert_eq!(interfaces.len(), 1);
        assert_eq!(InterfaceOwned::from_ww_bytes_owned(&interfaces[0]).expect("an interface").number, 0);
        assert!(live.interfaces().is_empty(), "each is told once");
    }

    #[test]
    fn losses_are_told_where_they_are_and_the_rest_at_the_end() {
        let mut live = Live::default();
        // option 4 of the packet: 2 lost before it
        let with_loss = bytes(&[6, 52, 0, 0, 3, 1, 1, 0, 0x0004_0008, 0, 2, 0, 52]);
        // the statistics at the end: option 5, 7 lost in all
        let statistics = bytes(&[5, 40, 0, 0, 9, 0x0005_0008, 0, 7, 0, 40]);
        live.feed(&[begun(1), with_loss, statistics].concat()).expect("it reads");
        assert_eq!(live.take_next().map(|packet| packet.lost.get()), Some(2));
        assert_eq!(live.lost_since().get(), 5);
    }

    #[test]
    fn a_capture_that_breaks_off_says_so() {
        let mut live = Live::default();
        live.feed(&[begun(1), packet(0, 3)[..20].to_vec()].concat()).expect("it reads");
        assert!(live.end().is_err());
        let mut nothing = Live::default();
        assert!(nothing.feed(b"no capture at all").is_err());
    }
}
