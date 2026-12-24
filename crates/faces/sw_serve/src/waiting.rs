//! The connections from other PCs that have not said a good token yet, and which wrong ones the log tells (AI-32).
//!
//! Neither shuts a PC out: whoever has the right token gets in, whatever else came from its address or from others.

use core::net::IpAddr;
use core::time::Duration;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;
use tokio::sync::oneshot;
use ww_si::Secs;

/// Most connections without a good token at once. An agent says its token at once, so it needs its place only shortly.
const WAITING_MAX: usize = 64;

/// Most wrong tries of one PC the log tells within [TRIES_SPAN].
const TOLD_MAX: usize = 10;

/// How long wrong tries count.
const TRIES_SPAN: Secs<u32> = Secs::new(60);

/// Most PCs whose wrong tries are counted at once; past that the one counted longest is forgotten.
const PCS_MAX: usize = 64;

/// The places of the connections without a good token, oldest first.
#[derive(Default)]
pub(crate) struct Waiting(Mutex<Vec<(IpAddr, oneshot::Sender<()>)>>);

impl Waiting {
    /// A place for a connection of `peer`, free again once it is dropped. It resolves when the place is given away: with
    /// [WAITING_MAX] taken, the address with the most of them loses its oldest.
    pub(crate) fn enter(&self, peer: IpAddr) -> oneshot::Receiver<()> {
        let mut places = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        places.retain(|(_, place)| !place.is_closed());
        if places.len() >= WAITING_MAX {
            let mut counts = HashMap::<IpAddr, usize>::new();
            for (of, _) in places.iter() {
                *counts.entry(*of).or_default() += 1;
            }
            let most = counts.values().copied().max();
            let oldest = places.iter().position(|(of, _)| counts.get(of).copied() == most);
            if let Some(oldest) = oldest {
                places.remove(oldest);
            }
        }
        let (held, place) = oneshot::channel();
        places.push((peer, held));
        place
    }
}

/// The wrong tries of each PC, and when the first of them was.
#[derive(Default)]
pub(crate) struct Tries(HashMap<IpAddr, (usize, Instant)>);

impl Tries {
    /// Counts a wrong try of `peer` at `now`; whether the log tells it, so that nobody fills the log.
    pub(crate) fn failed(&mut self, peer: IpAddr, now: Instant) -> bool {
        self.0.retain(|_, (_, first)| now.saturating_duration_since(*first) < Duration::from(TRIES_SPAN));
        if self.0.len() >= PCS_MAX && !self.0.contains_key(&peer) {
            let oldest = self.0.iter().min_by_key(|(_, (_, first))| *first).map(|(pc, _)| *pc);
            oldest.and_then(|oldest| self.0.remove(&oldest));
        }
        let (failed, _) = self.0.entry(peer).or_insert((0, now));
        *failed += 1;
        *failed <= TOLD_MAX
    }
}

#[cfg(test)]
mod tests {
    use super::{PCS_MAX, TOLD_MAX, TRIES_SPAN, Tries, WAITING_MAX, Waiting};
    use core::net::{IpAddr, Ipv4Addr};
    use core::time::Duration;
    use std::time::Instant;
    use tokio::sync::oneshot::error::TryRecvError;

    /// The PC `number` of a tailnet.
    fn pc(number: usize) -> IpAddr {
        Ipv4Addr::from_bits(0x6440_0000 + u32::try_from(number).expect("few")).into()
    }

    #[test]
    fn the_pc_with_the_most_connections_makes_room_for_others() {
        let waiting = Waiting::default();
        let mut other = waiting.enter(pc(2));
        let mut many: Vec<_> = (1..WAITING_MAX).map(|_| waiting.enter(pc(1))).collect();
        let mut late = waiting.enter(pc(3));
        assert_eq!(many[0].try_recv(), Err(TryRecvError::Closed), "its oldest went");
        for place in [&mut other, &mut late].into_iter().chain(&mut many[1..]) {
            assert_eq!(place.try_recv(), Err(TryRecvError::Empty));
        }
        many.pop();
        let _again = waiting.enter(pc(3));
        assert_eq!(many[1].try_recv(), Err(TryRecvError::Empty), "one that left made room");
    }

    #[test]
    fn a_pc_fills_no_log_and_hides_no_other() {
        let (mut tries, now) = (Tries::default(), Instant::now());
        for _ in 0..TOLD_MAX {
            assert!(tries.failed(pc(0), now));
        }
        assert!(!tries.failed(pc(0), now) && tries.failed(pc(1), now));
        assert!(tries.failed(pc(0), now + Duration::from(TRIES_SPAN)), "told again later");
        for number in 0..=PCS_MAX {
            assert!(tries.failed(pc(100 + number), now + Duration::from(TRIES_SPAN)), "PC {number}");
        }
        assert!(tries.0.len() <= PCS_MAX);
    }
}
