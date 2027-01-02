//! The items followed now: who follows each, who writes it, and its track or why it has none.

use crate::own::{Described, OwnKind};
use crate::pace::Pace;
use crate::runs::Runs;
use crate::track::{Track, Written};
use crate::{LIVE_TRACKS_MAX, LiveError, LiveItem};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_capture::eventfull_store::{LaneTrack, StoreError};
use sw_capture::{CaptureError, Captures, RunId, Tick};
use sw_delay::Delays;
use sw_device_capture::Now;
use sw_devices::{DeviceStream, Feed, readings_at, stream_at};
use sw_tree::Path;
use ww_si::units::Item;
use ww_si::{Count, Index, Millis, Nanos};

/// Most items known at once, those without a track included; a further one is refused without being noted.
const ITEMS_MAX: Count<Item, u16> = Count::new(1024);

/// How far behind the others the writer of an item may be before it gives way: a panel nobody sees draws no frame, and takes
/// no value.
const BEHIND_MAX: Nanos<i64> = Nanos::new(1_000_000_000);

/// Tells the feeders apart. The one made first has the lowest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct FeederId(u64);

/// A feeder as one of its values comes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Giver<'a> {
    pub id: FeederId,
    pub role: &'a str,
    pub every: Millis<u32>,
    /// When the value came, for one of its device: how far it is behind is measured then (REC-26).
    pub arrived: Option<Tick>,
}

/// What describes a value's track.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Origin<'a> {
    /// The device's API.
    Device(&'a Described),
    /// The panel, which made a value of this kind.
    Own(&'a OwnKind),
}

/// A feeder that gave values of an item.
#[derive(Debug, Clone)]
struct Follower {
    id: FeederId,
    every: Millis<u32>,
    /// Up to when it gave values or said that they hold.
    seen: Tick,
    /// The newest value it gave while another feeder wrote: it writes that first once it is its turn.
    unwritten: Option<(Tick, Vec<u8>)>,
    /// Its link is down or its device gone: it writes again from its next value on.
    gone: bool,
}

/// What an item has.
enum State {
    Open(Box<Track>),
    Refused {
        why: Arc<LiveError>,
        /// The API it was refused with: another one may have it. `None` when it is tried again with each value.
        with: Option<Arc<[u8]>>,
    },
}

/// One followed item.
struct Slot {
    followers: Vec<Follower>,
    state: State,
    /// The kind of the values a panel makes; `None` for an item of the device. One name keeps one kind.
    own: Option<OwnKind>,
}

impl Slot {
    /// Notes that `by` gave a value that stands at `at`; whether it is the one that writes.
    fn followed(&mut self, by: Giver<'_>, at: Tick) -> bool {
        match self.follower(by.id) {
            Some(follower) => (follower.gone, follower.seen) = (false, follower.seen.max(at)),
            None => self.followers.push(Follower {
                id: by.id,
                every: by.every,
                seen: at,
                unwritten: None,
                gone: false,
            }),
        }
        self.writer() == Some(by.id)
    }

    fn follower(&mut self, id: FeederId) -> Option<&mut Follower> {
        self.followers.iter_mut().find(|follower| follower.id == id)
    }

    /// The one that writes: that with the shortest time, the first of equals. Not one that fell behind the others.
    fn writer(&self) -> Option<FeederId> {
        let there = || self.followers.iter().filter(|follower| !follower.gone);
        let newest = there().map(|follower| follower.seen.0).max()?;
        let keeps_up = |follower: &&Follower| newest.saturating_sub(follower.seen.0) <= BEHIND_MAX.get();
        there()
            .filter(keeps_up)
            .min_by_key(|follower| (follower.every, follower.id))
            .map(|follower| follower.id)
    }

    /// Writes what `by` gave last while another feeder wrote, where that is newer than all that is written.
    fn catch_up(&mut self, by: Giver<'_>) -> Result<(), StoreError> {
        let unwritten = self.follower(by.id).and_then(|follower| follower.unwritten.take());
        match (unwritten, self.track()) {
            (Some((at, bytes)), Some(track)) if track.newest() < Some(at) => {
                track.write(Written { by: by.id, every: by.every, at, bytes: &bytes })
            }
            _ => Ok(()),
        }
    }

    /// Whether it has a track nobody follows any more.
    fn is_left(&self) -> bool {
        self.followers.is_empty() && matches!(self.state, State::Open(_))
    }

    fn track(&mut self) -> Option<&mut Track> {
        match &mut self.state {
            State::Open(track) => Some(track),
            State::Refused { .. } => None,
        }
    }

    /// Tells the readers of its track how far it is written.
    fn cover(&mut self, runs: &mut Runs) {
        if let Some(track) = self.track()
            && let Some(known) = track.known()
        {
            runs.cover(track.lane, known);
        }
    }

    /// What a store that refuses a write leaves: no track, with the reason.
    fn settle(&mut self, written: Result<(), StoreError>) {
        if let Err(error) = written {
            let with = self.track().map(|track| Arc::clone(&track.hash));
            self.state = State::Refused { why: Arc::new(CaptureError::Store(error).into()), with };
        }
    }
}

/// The items of a store.
pub(crate) struct Items {
    runs: Runs,
    slots: BTreeMap<LiveItem, Slot>,
    /// The role of each feeder there is.
    feeders: BTreeMap<FeederId, String>,
    next: FeederId,
    too_many: Arc<LiveError>,
    delays: Delays,
    /// The session's time, which tells when a value is stored; without it no delay is measured.
    pub(crate) now: Option<Now>,
}

impl Items {
    pub(crate) fn new(captures: Captures) -> Self {
        Self {
            delays: captures.delays().clone(),
            now: None,
            runs: Runs::new(captures),
            slots: BTreeMap::new(),
            feeders: BTreeMap::new(),
            next: FeederId(0),
            too_many: Arc::new(LiveError::TooMany { max: LIVE_TRACKS_MAX }),
        }
    }

    pub(crate) fn track(&self, item: &LiveItem) -> Option<LaneTrack> {
        match &self.slots.get(item)?.state {
            State::Open(track) => Some(track.lane),
            State::Refused { .. } => None,
        }
    }

    pub(crate) fn refused(&self, item: &LiveItem) -> Option<Arc<LiveError>> {
        match self.slots.get(item).map(|slot| &slot.state) {
            Some(State::Open(_)) => None,
            Some(State::Refused { why, .. }) => Some(Arc::clone(why)),
            None => self.is_full().then(|| Arc::clone(&self.too_many)),
        }
    }

    /// Whether no further item is noted.
    fn is_full(&self) -> bool {
        self.slots.len() >= usize::from(ITEMS_MAX.get())
    }

    /// A new feeder of the device under `role`.
    pub(crate) fn join(&mut self, role: &str) -> FeederId {
        let id = self.next;
        self.next = FeederId(id.0.saturating_add(1));
        self.feeders.insert(id, role.to_owned());
        id
    }

    /// The feeder `id` is dropped. What it followed goes on with the others, and stays open for one that comes while its
    /// device has any other feeder: a panel that changes its pace makes the new feeder before the old one goes.
    pub(crate) fn leave(&mut self, id: FeederId) {
        let Some(role) = self.feeders.remove(&id) else {
            return;
        };
        let last = !self.feeders.values().any(|other| *other == role);
        let mut free = Vec::new();
        for (item, slot) in self.slots.iter_mut().filter(|(item, _)| item.role == role) {
            slot.followers.retain(|follower| follower.id != id);
            let kept = !last && matches!(slot.state, State::Open(_));
            if slot.followers.is_empty() && !kept {
                free.push(item.clone());
            }
        }
        for item in free {
            self.end(&item);
        }
    }

    /// Ends the track of `item` and forgets who followed it; its values stay until the store forgets them.
    fn end(&mut self, item: &LiveItem) {
        self.close(item);
        self.slots.remove(item);
    }

    /// Takes the value `bytes` of the item `name`, which stands at `at`.
    pub(crate) fn give(&mut self, by: Giver<'_>, (name, origin): (&str, Origin<'_>), (at, bytes): (Tick, &[u8])) {
        let item = LiveItem { role: by.role.to_owned(), name: name.to_owned() };
        let Some(slot) = self.seat(&item, origin) else {
            return;
        };
        if !slot.followed(by, at) {
            if let Some(follower) = slot.follower(by.id) {
                follower.unwritten = Some((at, bytes.to_owned()));
            }
            return;
        }
        if self.is_due(&item, origin) {
            self.open(&item, origin);
        }
        if let Some(slot) = self.slots.get_mut(&item)
            && let Some(track) = slot.track()
        {
            let written = track.write(Written { by: by.id, every: by.every, at, bytes });
            if let (Ok(()), Some(arrived), Some(now)) = (&written, by.arrived, &self.now) {
                track.measure(at, arrived, now);
            }
            slot.settle(written);
            slot.cover(&mut self.runs);
        }
    }

    /// The slot of `item`, made where it is new; `None` where there is no room for it, or where it comes from elsewhere
    /// than its slot does.
    fn seat(&mut self, item: &LiveItem, origin: Origin<'_>) -> Option<&mut Slot> {
        let own = match origin {
            Origin::Device(_) => None,
            Origin::Own(kind) => Some(kind),
        };
        if !self.slots.contains_key(item) {
            if self.is_full() {
                return None;
            }
            let state = State::Refused { why: Arc::clone(&self.too_many), with: None };
            self.slots.insert(item.clone(), Slot { followers: Vec::new(), state, own: own.cloned() });
        }
        self.slots.get_mut(item).filter(|slot| slot.own.as_ref() == own)
    }

    /// Whether `item` needs a track: it has none yet and may get one, or its device describes it by another API now.
    fn is_due(&self, item: &LiveItem, origin: Origin<'_>) -> bool {
        // a panel's own value keeps its kind, and so its API
        let other = |hash: &Arc<[u8]>| matches!(origin, Origin::Device(described) if described.hash != *hash);
        match self.slots.get(item).map(|slot| &slot.state) {
            Some(State::Open(track)) => other(&track.hash),
            Some(State::Refused { with: Some(with), .. }) => other(with),
            Some(State::Refused { with: None, .. }) => self.has_room(),
            None => false,
        }
    }

    /// Closes the track `item` has under another API, if any: its followers stay.
    fn close(&mut self, item: &LiveItem) {
        if let Some(slot) = self.slots.get_mut(item)
            && let Some(track) = slot.track()
        {
            // it takes no more values: a store that refuses the gap refuses the next track with the reason
            let _gap = track.lose(None);
            let (lane, last) = (track.lane, track.known());
            // its writer goes back to the run before another opens it
            slot.state = State::Refused { why: Arc::clone(&self.too_many), with: None };
            self.runs.ended(item, lane, last);
        }
    }

    /// Opens the track of `item`, or notes why it has none.
    fn open(&mut self, item: &LiveItem, origin: Origin<'_>) {
        self.close(item);
        let made = match origin {
            Origin::Device(described) => Some(described.clone()),
            Origin::Own(kind) => kind.described(),
        };
        let state = match made {
            Some(described) => self.opened(item, origin, &described).unwrap_or_else(|why| {
                let again = matches!(why, LiveError::TooMany { .. });
                State::Refused {
                    why: Arc::new(why),
                    with: (!again).then(|| Arc::clone(&described.hash)),
                }
            }),
            // nothing defines its unit
            None => State::Refused {
                why: Arc::new(LiveError::NoTrack(item.clone())),
                with: Some(Arc::default()),
            },
        };
        if let Some(slot) = self.slots.get_mut(item) {
            slot.state = state;
        }
    }

    fn opened(&mut self, item: &LiveItem, origin: Origin<'_>, described: &Described) -> Result<State, LiveError> {
        type StreamAt<'a> = Box<dyn FnOnce(Index<Item, u32>) -> DeviceStream + 'a>;
        let (shape, stream): (_, StreamAt<'_>) = match origin {
            Origin::Device(described) => {
                let (stream, batched) = property(described, &item.name).ok_or_else(|| LiveError::NoTrack(item.clone()))?;
                let pace = if batched { Pace::Samples } else { Pace::Changes };
                ((pace, !stream.series), Box::new(move |_| stream))
            }
            Origin::Own(kind) => {
                // a power is computed from the samples of its device, so it stands at their ticks; a pin may be read again at
                // once after a click, and that level counts
                let pace = if *kind == OwnKind::Power { Pace::Samples } else { Pace::All };
                ((pace, true), Box::new(move |index| kind.stream(&item.name, index)))
            }
        };
        self.make_room()?;
        let used = self.used();
        let opened = self.runs.open((item, described), stream, &used)?;
        let mut track = Track::new(opened, Arc::clone(&described.hash), shape);
        // a value its panel made itself is no source of a device
        if matches!(origin, Origin::Device(_)) && self.now.is_some() {
            track.meter = Some(self.delays.meter(&item.role, &item.name, track.lane.track));
        }
        Ok(State::Open(Box::new(track)))
    }

    /// The runs with an open track.
    fn used(&self) -> BTreeSet<RunId> {
        let open = self.slots.values().filter_map(|slot| match &slot.state {
            State::Open(track) => track.lane.run,
            State::Refused { .. } => None,
        });
        open.collect()
    }

    /// Room for one more track: one nobody follows any more ends where all are taken.
    fn make_room(&mut self) -> Result<(), LiveError> {
        if self.open_count().get() < u64::from(LIVE_TRACKS_MAX.get()) {
            return Ok(());
        }
        let free = self.slots.iter().find(|(_, slot)| slot.is_left()).map(|(item, _)| item.clone());
        let free = free.ok_or(LiveError::TooMany { max: LIVE_TRACKS_MAX })?;
        self.end(&free);
        Ok(())
    }

    /// Whether one more track may open.
    fn has_room(&self) -> bool {
        self.open_count().get() < u64::from(LIVE_TRACKS_MAX.get()) || self.slots.values().any(Slot::is_left)
    }

    fn open_count(&self) -> Count<Item, u64> {
        Count::new(self.slots.values().filter(|slot| matches!(slot.state, State::Open(_))).count() as u64)
    }

    /// Leaves a gap in what the feeder `id` writes of the items `which`, from the last value on or from `from`.
    pub(crate) fn lose(&mut self, id: FeederId, which: impl Fn(&LiveItem) -> bool, from: Option<Tick>) {
        for (_, slot) in self.slots.iter_mut().filter(|(item, _)| which(item)) {
            if slot.writer() == Some(id)
                && let Some(track) = slot.track()
            {
                let lost = track.lose(from);
                slot.settle(lost);
                slot.cover(&mut self.runs);
            }
        }
    }

    /// The link of the feeder `by` is up and all that came was given: what it writes and the device sends after a change
    /// alone holds up to `now`, and so does a power computed from it. Whether anything holds.
    pub(crate) fn hold(&mut self, by: Giver<'_>, now: Tick) -> bool {
        let mut any = false;
        for slot in self.slots.values_mut() {
            let Some(follower) = slot.follower(by.id).filter(|follower| !follower.gone) else {
                continue;
            };
            follower.seen = follower.seen.max(now);
            // a panel reads the other values of its own again itself
            if !matches!(slot.own, None | Some(OwnKind::Power)) {
                continue;
            }
            let writes = slot.writer() == Some(by.id);
            if writes {
                let written = slot.catch_up(by);
                slot.settle(written);
            }
            let Some(track) = slot.track() else { continue };
            // one that waits for its turn has to come again too: the writer may be hidden meanwhile
            any |= track.is_held();
            if writes {
                let before = track.known();
                let held = track.hold(by.every, now);
                let moved = track.known() != before;
                slot.settle(held);
                if moved {
                    slot.cover(&mut self.runs);
                }
            }
        }
        any
    }

    /// The link of the feeder `id` is down or its device gone: a gap in what it writes, and others may write.
    pub(crate) fn gone(&mut self, id: FeederId) {
        self.lose(id, |_| true, None);
        for follower in self.slots.values_mut().flat_map(|slot| &mut slot.followers) {
            follower.gone |= follower.id == id;
        }
    }
}

/// The property `name` of a device, and whether the device sends each sample it takes; `None` for any other item. One that the
/// device does not let be observed gives the values that its panel reads again and again.
fn property(described: &Described, name: &str) -> Option<(DeviceStream, bool)> {
    let path = Path::parse(name, &described.api).ok()?.wire();
    let observed = stream_at(&described.api, name.to_owned(), path.clone(), Vec::new()).ok()?;
    let stream = observed.or_else(|| readings_at(&described.api, name, path))?;
    match stream.feed {
        Feed::Property { batched } => Some((stream, batched)),
        Feed::Stream => None,
    }
}
