//! Where the owner and the guests of a link look (SHR-3), kept at the owner's end: the newest of each, and nothing else.
//!
//! A guest's look lies with the guest, so it goes the moment the person ends that guest or the link. What comes from a
//! guest is checked before it is kept, and taken at most [LOOKS_PER_SECOND_MAX] times a second.

use crate::guests::{Guest, Key};
use crate::share::Share;
use core::time::Duration;
use std::collections::BTreeSet;
use sw_commands::{LOOK_LANES_MAX, LinkEnd, Look, Onlooker, OnlookerId, Picked, Pointed, Tick, TickSpan, TrackId};
use sw_share_api::ShareError;
use sw_share_guest_api::{
    GuestError, LANES_MAX, LOOKS_PER_SECOND_MAX, Lane, LookOwned, NAME_MAX, PEOPLE_MAX, PeopleMark, PeopleNowOwned, PersonOwned,
    PickedOwned, Stretch,
};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// The time between two looks of one person.
pub(crate) const LOOK_EVERY: Duration = Duration::from_millis(1_000 / LOOKS_PER_SECOND_MAX as u64);
/// How many looks may come at once after a pause: the link may have held them up.
const BURST: u32 = 4;
/// What the owner is called at the other end: no setting names the person of a PC.
pub(crate) const OWNER: &str = "Owner";
/// The number of the owner among the people of a link; guests count from 1.
pub(crate) const OWNER_ID: u32 = 0;

const _: () = assert!(LOOK_LANES_MAX == LANES_MAX, "a selection told by the window fits the wire");
const _: () = assert!(crate::guests::PLACES_MAX < PEOPLE_MAX, "all guests and the owner fit one answer");

/// Lets something happen [LOOKS_PER_SECOND_MAX] times a second, after a pause [BURST] times more at once.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Pace {
    /// When what was let through so far is used up.
    used_until: Duration,
}

impl Pace {
    /// Whether it may happen at `now`.
    pub(crate) fn lets(&mut self, now: Duration) -> bool {
        let used = self.used_until.max(now);
        if used - now > LOOK_EVERY * BURST {
            return false;
        }
        self.used_until = used.saturating_add(LOOK_EVERY);
        true
    }
}

/// The newest look of one person.
#[derive(Debug, Clone)]
pub(crate) struct Slot {
    look: Look,
    /// When it came.
    at: Duration,
    /// The change it was.
    mark: u64,
}

/// What of a link's looks belongs to no guest.
pub(crate) struct Scene {
    /// Where the owner looks; `None` while no window shows the project.
    owner: Option<Slot>,
    /// Whether the guests see each other.
    pub(crate) is_together: bool,
    /// Counts the changes.
    mark: u64,
    /// The last change of who is listed.
    listed: u64,
    /// The guests who looked at that change.
    there: BTreeSet<Key>,
}

impl Scene {
    pub(crate) fn new(is_together: bool) -> Self {
        Self {
            owner: None,
            is_together,
            mark: 1,
            listed: 1,
            there: BTreeSet::new(),
        }
    }

    fn next(&mut self) -> u64 {
        self.mark = self.mark.wrapping_add(1).max(1);
        self.mark
    }

    /// The guests `there` look now.
    fn note(&mut self, there: BTreeSet<Key>) {
        if self.there != there {
            self.there = there;
            self.listed = self.next();
        }
    }

    /// Lets go of the owner's look: no window shows the project any more.
    pub(crate) fn forget_owner(&mut self) {
        if self.owner.take().is_some() {
            self.listed = self.next();
        }
    }

    /// Sets whether the guests see each other.
    pub(crate) fn set_together(&mut self, on: bool) {
        self.is_together = on;
        self.listed = self.next();
    }
}

impl Share {
    /// The guest with `key` looks so now.
    ///
    /// # Errors
    ///
    /// `NotLetIn`, `Busy` where it tells more than it may, `BadLook` where a time ends before it starts.
    pub(crate) fn look(&self, key: &Key, look: &LookOwned) -> Result<(), GuestError> {
        let now = self.common.time.now();
        {
            let mut live = self.live().ok_or(GuestError::NotLetIn)?;
            let state = &mut *live;
            let guest = state.guests.who_is_in(key).ok_or(GuestError::NotLetIn)?;
            if !guest.tells.lets(now) {
                return Err(GuestError::Busy);
            }
            let look = read(look).ok_or(GuestError::BadLook)?;
            guest.look = Some(Slot { look, at: now, mark: state.scene.next() });
        }
        self.looked();
        Ok(())
    }

    /// The owner looks so now.
    pub(crate) fn owner_looks(&self, look: &Look) {
        let now = self.common.time.now();
        {
            let Some(mut state) = self.live() else { return };
            if state.scene.owner.as_ref().is_some_and(|slot| slot.look == *look) {
                return;
            }
            let is_new = state.scene.owner.is_none();
            let mark = state.scene.next();
            state.scene.owner = Some(Slot { look: look.clone(), at: now, mark });
            if is_new {
                state.scene.listed = mark;
            }
        }
        self.looked();
    }

    /// Whether the guest with `key` may ask about the others now.
    ///
    /// # Errors
    ///
    /// `NotLetIn`, `Busy` where it asks more often than it may.
    pub(crate) fn may_hear(&self, key: &Key) -> Result<(), GuestError> {
        let now = self.common.time.now();
        let mut state = self.live().ok_or(GuestError::NotLetIn)?;
        let guest = state.guests.who_is_in(key).ok_or(GuestError::NotLetIn)?;
        if guest.hears.lets(now) { Ok(()) } else { Err(GuestError::Busy) }
    }

    /// Who looks besides the guest with `key`, as far as it may see them.
    ///
    /// # Errors
    ///
    /// `NotLetIn`.
    pub(crate) fn people(&self, key: &Key) -> Result<PeopleNowOwned, GuestError> {
        let (connected, now) = (self.connected(), self.common.time.now());
        let mut live = self.live().ok_or(GuestError::NotLetIn)?;
        let state = &mut *live;
        state.guests.who_is_in(key).ok_or(GuestError::NotLetIn)?;
        state.scene.note(state.guests.looking(&connected).copied().collect());
        let scene = &state.scene;
        let owner = scene.owner.iter().map(|slot| (OWNER_ID, OWNER, slot));
        let others = state.guests.looks(&scene.there).filter(|(other, _, _)| scene.is_together && *other != key);
        let seen: Vec<_> = owner.chain(others.map(|(_, guest, slot)| (guest.id.0, guest.name.as_str(), slot))).collect();
        let mark = seen.iter().map(|(_, _, slot)| slot.mark).fold(scene.listed, u64::max);
        let people = seen.into_iter().take(PEOPLE_MAX).map(|(id, name, slot)| PersonOwned {
            id,
            name: MaxLen::new(name.to_owned()).expect("a guest's name came within NAME_MAX"),
            still: Millis::new(u32::try_from(now.saturating_sub(slot.at).as_millis()).unwrap_or(u32::MAX)),
            look: sent(&slot.look),
        });
        Ok(PeopleNowOwned {
            mark: PeopleMark(mark),
            people: MaxLen::new(people.collect()).expect("taken to fit"),
        })
    }

    /// The guests who look, for the owner's own window.
    pub(crate) fn onlookers(&self) -> Vec<Onlooker> {
        let (connected, now) = (self.connected(), self.common.time.now());
        let Some(state) = self.live() else { return Vec::new() };
        let there = state.guests.looking(&connected).copied().collect();
        let looks = state.guests.looks(&there).map(|(_, guest, slot)| Onlooker {
            id: OnlookerId { link: LinkEnd::Own(self.id), person: guest.id.0 },
            name: guest.name.clone(),
            still: now.saturating_sub(slot.at),
            look: slot.look.clone(),
        });
        looks.collect()
    }

    /// Sets whether the guests see each other, in the file of a kept link too.
    ///
    /// # Errors
    ///
    /// The link ended, or its file could not be written; then nothing changed.
    pub(crate) fn set_together(&self, on: bool) -> Result<(), CallError<ShareError>> {
        {
            // held while the file is written: a link that ends meanwhile removes that file after, and it does not come back
            let mut state = self.live().ok_or(CallError::Api(ShareError::Ended))?;
            if let Some(file) = &state.kept {
                let written = file.change(|kept| kept.together = on);
                written.map_err(|error| Error::unavailable(format!("the kept link cannot be changed: {error}")))?;
            }
            state.scene.set_together(on);
        }
        self.tell();
        Ok(())
    }

    /// Wakes those who wait for a look, and the windows.
    pub(crate) fn looked(&self) {
        self.looks.send_modify(|news| *news = news.wrapping_add(1));
        (self.common.looked)();
    }
}

impl crate::guests::Guests {
    /// The guests among `there` who told where they look, by their numbers.
    fn looks<'a>(&'a self, there: &'a BTreeSet<Key>) -> impl Iterator<Item = (&'a Key, &'a Guest, &'a Slot)> {
        let mut looks: Vec<_> = there
            .iter()
            .filter_map(|key| self.get(key).map(|guest| (key, guest)))
            .filter_map(|(key, guest)| guest.look.as_ref().map(|slot| (key, guest, slot)))
            .collect();
        looks.sort_unstable_by_key(|(_, guest, _)| guest.id);
        looks.into_iter()
    }
}

/// `look` as it goes over a link.
pub(crate) fn sent(look: &Look) -> LookOwned {
    let stretch = |span: TickSpan| Stretch { start: Nanos::new(span.start().0), end: Nanos::new(span.end().0) };
    LookOwned {
        pointer: look.pointer.map(|pointed| sw_share_guest_api::Pointed {
            at: Nanos::new(pointed.at.0),
            lane: pointed.lane.map(|lane| Lane(lane.0)),
        }),
        picked: look.picked.as_ref().map(|picked| PickedOwned {
            span: stretch(picked.span),
            lanes: MaxLen::new(picked.lanes.iter().take(LANES_MAX).map(|lane| Lane(lane.0)).collect()).expect("taken to fit"),
        }),
        shown: look.shown.map(stretch),
    }
}

/// `look` as it came over a link; `None` where a time in it ends before it starts.
pub(crate) fn read(look: &LookOwned) -> Option<Look> {
    let span = |stretch: &Stretch| TickSpan::new(Tick(stretch.start.get()), Tick(stretch.end.get()));
    let picked = match &look.picked {
        Some(picked) => Some(Picked {
            span: span(&picked.span)?,
            lanes: picked.lanes.iter().map(|lane| TrackId(lane.0)).collect(),
        }),
        None => None,
    };
    let shown = match &look.shown {
        Some(shown) => Some(span(shown)?),
        None => None,
    };
    let pointer = look.pointer.map(|pointed| Pointed {
        at: Tick(pointed.at.get()),
        lane: pointed.lane.map(|lane| TrackId(lane.0)),
    });
    Some(Look { pointer, picked, shown })
}

/// The name a guest called `name` is shown by to other guests: never one that stands for the owner.
pub(crate) fn name_of(id: u32, name: &str) -> String {
    match crate::name::guest(name, NAME_SHOWN_MAX) {
        _ if id == OWNER_ID => OWNER.to_owned(),
        Some(name) if name.to_lowercase() == OWNER.to_lowercase() => format!("{name} (guest {id})"),
        Some(name) => name.to_owned(),
        None => format!("Guest {id}"),
    }
}

/// Most characters of a name from another PC that are shown over the timeline.
const NAME_SHOWN_MAX: usize = 64;
const _: () = assert!(NAME_SHOWN_MAX <= NAME_MAX, "a name of that many characters comes over the wire");

#[cfg(test)]
mod tests {
    use super::{BURST, LOOK_EVERY, LOOKS_PER_SECOND_MAX, Pace, name_of, read, sent};
    use core::time::Duration;
    use sw_commands::{Look, Picked, Pointed, Tick, TickSpan, TrackId};
    use ww_si::Nanos;

    #[test]
    fn a_flood_is_cut_to_twenty_a_second() {
        let mut pace = Pace::default();
        let start = Duration::from_secs(5);
        let first = (0..1_000).filter(|_| pace.lets(start)).count();
        assert_eq!(first, BURST as usize + 1, "at once only what a slow link may have held up");
        let mut let_through = 0;
        for milli in 1..=10_000 {
            let_through += u32::from(pace.lets(start + Duration::from_millis(milli)));
        }
        assert_eq!(let_through, 10 * LOOKS_PER_SECOND_MAX);
    }

    #[test]
    fn one_that_keeps_the_pace_is_never_cut() {
        let mut pace = Pace::default();
        assert!((0..1_000).all(|n| pace.lets(LOOK_EVERY * n)));
    }

    #[test]
    fn a_look_reads_back_as_it_was_told_and_a_time_that_runs_backward_is_none() {
        let span = |start, end| TickSpan::new(Tick(start), Tick(end)).expect("forward");
        let look = Look {
            pointer: Some(Pointed { at: Tick(-7), lane: Some(TrackId(3)) }),
            picked: Some(Picked { span: span(1, 2), lanes: vec![TrackId(3), TrackId(4)] }),
            shown: Some(span(0, 9)),
        };
        assert_eq!(read(&sent(&look)), Some(look.clone()));
        assert_eq!(read(&sent(&Look::default())), Some(Look::default()));
        let mut backward = sent(&look);
        backward.shown.as_mut().expect("shown").end = Nanos::new(-1);
        assert_eq!(read(&backward), None);
    }

    #[test]
    fn no_guest_passes_for_the_owner_and_no_name_hides_anything() {
        assert_eq!(name_of(0, "whatever"), "Owner");
        assert_eq!(name_of(3, "owner"), "owner (guest 3)");
        assert_eq!(name_of(3, " Ada "), "Ada");
        assert_eq!(name_of(3, "a\u{202e}b"), "Guest 3");
    }
}
