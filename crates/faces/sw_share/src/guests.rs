//! Who may look at a shared project: those who ask, those let in and those turned away, within the limits of the settings.
//!
//! No connection is held here: the caller says whose keys are connected now.

use crate::looks::{Pace, Slot};
use core::time::Duration;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use sw_settings::ShareSettings;
use sw_share_api::{GuestId, ShareError};
use sw_share_guest_api::GuestError;
use tokio::sync::Semaphore;

/// The key a guest's app made for the link, as the handshake proved it.
pub(crate) type Key = [u8; 32];

/// Most guests one link takes at once, and most that ask at once, whatever is set: a list of them stays short.
pub(crate) const PLACES_MAX: usize = 64;
/// Calls about looks that one guest may have at once: two connections, each telling and asking.
pub(crate) const LOOK_CALLS_MAX: usize = 4;
/// Most guests let in that are remembered, those who are away among them.
const LET_IN_MAX: usize = 128;
/// Most keys remembered as refused. A key costs nothing to make, so an older one that asks again is no new danger.
const REFUSED_MAX: usize = 1024;

/// A guest of a link.
#[derive(Debug, Clone)]
pub(crate) struct Guest {
    pub(crate) id: GuestId,
    /// What it called itself first: a name never changes while the person looks at the question.
    pub(crate) name: String,
    pub(crate) is_in: bool,
    /// When it asked.
    pub(crate) since: Duration,
    /// What it was sent.
    pub(crate) sent: u64,
    /// Its requests that may still start.
    pub(crate) requests: Arc<Semaphore>,
    /// One of its reads at a time waits for the upload, so guests take turns.
    pub(crate) turn: Arc<Semaphore>,
    /// Its calls about looks that may still start: they take no place from its requests.
    pub(crate) look_calls: Arc<Semaphore>,
    /// Where it looks, once it told.
    pub(crate) look: Option<Slot>,
    /// How often it may tell where it looks.
    pub(crate) tells: Pace,
    /// How often it may ask where the others look.
    pub(crate) hears: Pace,
}

/// The guests of a link.
pub(crate) struct Guests {
    guests_max: usize,
    asking_max: usize,
    requests_max: usize,
    next: u32,
    guests: BTreeMap<Key, Guest>,
    refused: VecDeque<Key>,
    /// Those who proved the secret and did not say their name yet, with when they came.
    silent: BTreeMap<Key, Duration>,
    /// How many came in vain for want of a free place.
    pub(crate) turned_away: u32,
}

impl Guests {
    pub(crate) fn new(settings: &ShareSettings) -> Self {
        Self {
            guests_max: settings.guests_max.get().min(PLACES_MAX),
            asking_max: settings.asking_max.get().min(PLACES_MAX),
            requests_max: settings.requests_max.get().min(Semaphore::MAX_PERMITS),
            next: 1,
            guests: BTreeMap::new(),
            refused: VecDeque::new(),
            silent: BTreeMap::new(),
            turned_away: 0,
        }
    }

    /// Whether `key`, which proved the secret, may connect at `now` while the keys `connected` are.
    pub(crate) fn may_come(&mut self, key: &Key, now: Duration, connected: &BTreeSet<Key>) -> bool {
        if self.refused.contains(key) {
            return false;
        }
        match self.guests.get(key) {
            Some(guest) if guest.is_in => {
                let others = self.looking(connected).filter(|other| *other != key).count();
                let has_place = others < self.guests_max;
                self.turned_away = self.turned_away.saturating_add(u32::from(!has_place));
                has_place
            }
            Some(_) => true,
            None => {
                self.silent.insert(*key, now);
                true
            }
        }
    }

    /// The guests let in that are connected.
    pub(crate) fn looking<'a>(&'a self, connected: &'a BTreeSet<Key>) -> impl Iterator<Item = &'a Key> {
        self.guests
            .iter()
            .filter(|(key, guest)| guest.is_in && connected.contains(*key))
            .map(|(key, _)| key)
    }

    /// `key` says its name, already checked, at `now`: it asks, once, or is known already.
    ///
    /// # Errors
    ///
    /// `NotLetIn` for one refused before, `Busy` where as many ask as may.
    pub(crate) fn knock(&mut self, key: &Key, name: &str, now: Duration, connected: &BTreeSet<Key>) -> Result<(), GuestError> {
        if self.refused.contains(key) {
            return Err(GuestError::NotLetIn);
        }
        self.silent.remove(key);
        if self.guests.contains_key(key) {
            return Ok(());
        }
        self.forget_gone(connected);
        if self.guests.values().filter(|guest| !guest.is_in).count() >= self.asking_max {
            self.turned_away = self.turned_away.saturating_add(1);
            // it is ended like one that says nothing, unless it asks again
            self.silent.insert(*key, now);
            return Err(GuestError::Busy);
        }
        let guest = Guest {
            id: GuestId(self.next),
            name: name.to_owned(),
            is_in: false,
            since: now,
            sent: 0,
            requests: Arc::new(Semaphore::new(self.requests_max)),
            turn: Arc::new(Semaphore::new(1)),
            look_calls: Arc::new(Semaphore::new(LOOK_CALLS_MAX)),
            look: None,
            tells: Pace::default(),
            hears: Pace::default(),
        };
        self.next = self.next.wrapping_add(1);
        self.guests.insert(*key, guest);
        Ok(())
    }

    /// Takes back the questions of those who left.
    pub(crate) fn forget_gone(&mut self, connected: &BTreeSet<Key>) {
        self.guests.retain(|key, guest| guest.is_in || connected.contains(key));
    }

    /// The guest with `key`.
    pub(crate) fn get(&self, key: &Key) -> Option<&Guest> {
        self.guests.get(key)
    }

    /// The guest with `key`, if it is let in.
    pub(crate) fn who_is_in(&mut self, key: &Key) -> Option<&mut Guest> {
        self.guests.get_mut(key).filter(|guest| guest.is_in)
    }

    /// Notes that the guest with `key` was sent `len` bytes more.
    pub(crate) fn sent(&mut self, key: &Key, len: u64) {
        if let Some(guest) = self.guests.get_mut(key) {
            guest.sent = guest.sent.saturating_add(len);
        }
    }

    /// Every guest with its key, by when it asked.
    pub(crate) fn all(&self) -> Vec<(Key, Guest)> {
        let mut all: Vec<_> = self.guests.iter().map(|(key, guest)| (*key, guest.clone())).collect();
        all.sort_unstable_by_key(|(_, guest)| guest.id);
        all
    }

    fn key_of(&self, id: GuestId) -> Result<Key, ShareError> {
        self.guests
            .iter()
            .find(|(_, guest)| guest.id == id)
            .map(|(key, _)| *key)
            .ok_or(ShareError::NoSuchGuest)
    }

    /// Lets guest `id`, who asks, in.
    ///
    /// # Errors
    ///
    /// `NoSuchGuest`, `NotAsking` where it is in or left, `GuestsFull`.
    pub(crate) fn let_in(&mut self, id: GuestId, connected: &BTreeSet<Key>) -> Result<(), ShareError> {
        let key = self.key_of(id)?;
        if !connected.contains(&key) || self.guests.get(&key).is_none_or(|guest| guest.is_in) {
            return Err(ShareError::NotAsking);
        }
        if self.looking(connected).count() >= self.guests_max {
            return Err(ShareError::GuestsFull);
        }
        let mut away: Vec<_> = self.guests.iter().filter(|(key, guest)| guest.is_in && !connected.contains(*key)).collect();
        if self.guests.values().filter(|guest| guest.is_in).count() >= LET_IN_MAX {
            away.sort_unstable_by_key(|(_, guest)| guest.id);
            if let Some(oldest) = away.first().map(|(key, _)| **key) {
                self.guests.remove(&oldest);
            }
        }
        if let Some(guest) = self.guests.get_mut(&key) {
            guest.is_in = true;
        }
        Ok(())
    }

    /// Refuses guest `id`, whether it asks or is in, for good: its key, whose connections the caller ends.
    ///
    /// # Errors
    ///
    /// `NoSuchGuest`.
    pub(crate) fn refuse(&mut self, id: GuestId) -> Result<Key, ShareError> {
        let key = self.key_of(id)?;
        self.guests.remove(&key);
        if self.refused.len() >= REFUSED_MAX {
            self.refused.pop_front();
        }
        self.refused.push_back(key);
        Ok(key)
    }

    /// Those who proved the secret at least `wait` before `now` and said no name since: the caller ends them.
    pub(crate) fn take_silent(&mut self, now: Duration, wait: Duration) -> Vec<Key> {
        let late: Vec<Key> = self
            .silent
            .iter()
            .filter(|(_, came)| now.saturating_sub(**came) >= wait)
            .map(|(key, _)| *key)
            .collect();
        for key in &late {
            self.silent.remove(key);
        }
        late
    }

    /// Lets go of every guest.
    pub(crate) fn clear(&mut self) {
        self.guests.clear();
        self.silent.clear();
        self.refused.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{Guests, Key, REFUSED_MAX};
    use core::num::NonZeroUsize;
    use core::time::Duration;
    use std::collections::BTreeSet;
    use sw_settings::ShareSettings;
    use sw_share_api::{GuestId, ShareError};
    use sw_share_guest_api::GuestError;

    const NOW: Duration = Duration::from_secs(1);

    fn key(n: usize) -> Key {
        let mut key = [0; 32];
        key[..8].copy_from_slice(&(n as u64).to_le_bytes());
        key
    }

    fn keys(n: usize) -> BTreeSet<Key> {
        (0..n).map(key).collect()
    }

    fn guests() -> Guests {
        Guests::new(&ShareSettings::default())
    }

    #[test]
    fn eight_ask_at_once_and_the_ninth_is_turned_away_until_one_leaves() {
        let (mut guests, all) = (guests(), keys(9));
        for n in 0..8 {
            assert_eq!(guests.knock(&key(n), "Ada", NOW, &all), Ok(()));
            assert_eq!(guests.knock(&key(n), "Ada", NOW, &all), Ok(()), "one question for each key");
        }
        assert_eq!(guests.knock(&key(8), "Ada", NOW, &all), Err(GuestError::Busy));
        assert_eq!((guests.all().len(), guests.turned_away), (8, 1));
        let without_first: BTreeSet<Key> = all.into_iter().filter(|k| *k != key(0)).collect();
        assert_eq!(
            guests.knock(&key(8), "Ada", NOW, &without_first),
            Ok(()),
            "the first left and took its question along"
        );
    }

    #[test]
    fn eight_look_at_once_and_the_ninth_waits_for_a_place() {
        let (mut guests, all) = (guests(), keys(9));
        for n in 0..8 {
            guests.knock(&key(n), "Ada", NOW, &all).expect("asks");
            guests.let_in(GuestId(u32::try_from(n).expect("small") + 1), &all).expect("let in");
        }
        guests.knock(&key(8), "Bob", NOW, &all).expect("asks");
        assert_eq!(guests.let_in(GuestId(9), &all), Err(ShareError::GuestsFull));
        let mut without_first = all.clone();
        without_first.remove(&key(0));
        assert_eq!(guests.let_in(GuestId(9), &without_first), Ok(()), "one is away");
        assert!(!guests.may_come(&key(0), NOW, &without_first), "and finds its place taken");
        assert_eq!(guests.turned_away, 1);
    }

    #[test]
    fn a_guest_refused_does_not_come_back_and_a_name_stays_as_it_was_asked_with() {
        let (mut guests, all) = (guests(), keys(2));
        guests.knock(&key(0), "Ada", NOW, &all).expect("asks");
        guests.knock(&key(0), "Bob", NOW, &all).expect("known");
        assert_eq!(guests.all()[0].1.name, "Ada");
        assert_eq!(guests.refuse(GuestId(1)), Ok(key(0)));
        assert_eq!(guests.knock(&key(0), "Ada", NOW, &all), Err(GuestError::NotLetIn));
        assert!(!guests.may_come(&key(0), NOW, &all));
        assert_eq!(guests.let_in(GuestId(1), &all), Err(ShareError::NoSuchGuest));
    }

    #[test]
    fn who_says_no_name_is_ended_and_the_refused_are_bounded() {
        let (mut guests, wait) = (guests(), Duration::from_secs(10));
        assert!(guests.may_come(&key(0), NOW, &BTreeSet::new()));
        assert!(guests.take_silent(NOW, wait).is_empty());
        assert_eq!(guests.take_silent(NOW + wait, wait), [key(0)]);
        for n in 0..=REFUSED_MAX {
            guests.knock(&key(n), "Ada", NOW, &keys(0)).expect("asks");
            guests.refuse(GuestId(u32::try_from(n).expect("small") + 1)).expect("there");
        }
        assert_eq!(guests.refused.len(), REFUSED_MAX);
    }

    #[test]
    fn set_to_one_the_limits_hold_at_one() {
        let settings = ShareSettings {
            asking_max: NonZeroUsize::MIN,
            guests_max: NonZeroUsize::MIN,
            ..ShareSettings::default()
        };
        let (mut guests, all) = (Guests::new(&settings), keys(3));
        guests.knock(&key(0), "Ada", NOW, &all).expect("asks");
        assert_eq!(guests.knock(&key(1), "Bob", NOW, &all), Err(GuestError::Busy));
        guests.let_in(GuestId(1), &all).expect("let in");
        guests.knock(&key(1), "Bob", NOW, &all).expect("asks");
        assert_eq!(guests.let_in(GuestId(2), &all), Err(ShareError::GuestsFull));
    }
}
