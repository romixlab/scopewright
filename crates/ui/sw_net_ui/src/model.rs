//! The packets of the list, read page by page while it is scrolled.
//!
//! A list belongs to one filter. A new filter makes a new list, and dropping the old one cancels its read, so a late answer
//! for an old filter reaches nothing.

use egui::Context;
use sw_api::Caller;
use sw_api::sw_api_types::{SessionTime, TrackRef};
use sw_api::sw_capture_api::ItemPlace;
use sw_net_api::{Net as _, PACKETS_PAGE_MAX, PacketLineOwned, PacketPageOwned};
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::{Promise, Spec};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// How soon a read that failed is made again.
const AGAIN: Millis<u64> = Millis::new(3_000);
/// Most packets the list holds.
pub(crate) const LINES_MAX: usize = 100_000;

/// The packets of a track that pass one filter, as far as they were read.
pub(crate) struct PacketList {
    track: TrackRef,
    filter: String,
    lines: Vec<PacketLineOwned>,
    /// Known from the first page on.
    origin: Option<Origin>,
    /// The letters of the longest address in them.
    widest: usize,
    /// The packet the next page goes on from.
    cursor: Option<ItemPlace>,
    /// Packets looked at up to `cursor`.
    before: Count<Item, u64>,
    /// Packets looked at in all.
    looked_at: Count<Item, u64>,
    reach: Reach,
    reading: Option<Reading>,
    /// The session changed since the last read began.
    is_changed: bool,
    /// Why the last read failed, until one goes through.
    failed: Option<String>,
    /// After a failure nothing is read before this time of the window's clock.
    rests_until: Option<Millis<u64>>,
}

/// What the times of the packets are counted from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Origin {
    /// When the first packet of the capture came, whatever the filter.
    pub(crate) first: SessionTime,
    /// Where time 0 of the session stands in UTC, from the Unix epoch.
    pub(crate) zero: Nanos<i64>,
}

/// What a read gave.
struct Answer {
    page: PacketPageOwned,
    /// Where it was asked for; `None` also in a capture without a packet.
    origin: Option<Origin>,
}

/// How far a list was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Not at all.
    Nothing,
    /// Packets after its last were not looked at.
    Part,
    /// To the end of the track.
    End,
}

/// The read that runs.
enum Reading {
    /// The next page.
    Page(Promise<Answer, Failed>),
    /// Whether the track is still there.
    Look(Promise<Answer, Failed>),
}

/// The order of the packets of a track.
fn order(packet: &ItemPlace) -> (i64, u64) {
    (packet.at.raw(), packet.nth.get())
}

impl PacketList {
    /// The packets of `track` that pass `filter`, none read yet.
    pub(crate) fn new(track: TrackRef, filter: String) -> Self {
        Self {
            track,
            filter,
            lines: Vec::new(),
            origin: None,
            widest: 0,
            cursor: None,
            before: Count::new(0),
            looked_at: Count::new(0),
            reach: Reach::Nothing,
            reading: None,
            is_changed: false,
            failed: None,
            rests_until: None,
        }
    }

    /// The track.
    pub(crate) fn track(&self) -> TrackRef {
        self.track
    }

    /// The filter in force.
    pub(crate) fn filter(&self) -> &str {
        &self.filter
    }

    /// The packets read, in the order of time.
    pub(crate) fn lines(&self) -> &[PacketLineOwned] {
        &self.lines
    }

    /// What their times are counted from; there once a packet is.
    pub(crate) fn origin(&self) -> Option<Origin> {
        self.origin
    }

    /// The letters of the longest address in them.
    pub(crate) fn widest(&self) -> usize {
        self.widest
    }

    /// How many packets were looked at.
    pub(crate) fn looked_at(&self) -> Count<Item, u64> {
        self.looked_at
    }

    /// How far it was read.
    pub(crate) fn reach(&self) -> Reach {
        self.reach
    }

    /// Whether it holds as many packets as it may.
    pub(crate) fn is_full(&self) -> bool {
        self.lines.len() >= LINES_MAX
    }

    /// Why the last read failed.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// The row of `packet`, if it is among those read.
    pub(crate) fn row_of(&self, packet: ItemPlace) -> Option<usize> {
        self.lines.binary_search_by_key(&order(&packet), |line| order(&line.packet)).ok()
    }

    /// The session changed: more packets may have come, or the track is gone.
    pub(crate) fn changed(&mut self) {
        self.is_changed = true;
    }

    /// Takes the answer of the read that ran. Call it once a frame, before the list is drawn.
    pub(crate) fn poll(&mut self, ctx: &Context) {
        let Some(reading) = &mut self.reading else { return };
        let (Reading::Page(promise) | Reading::Look(promise)) = reading;
        if promise.is_waiting() {
            return;
        }
        let answer = promise.take();
        let is_page = matches!(reading, Reading::Page(_));
        self.reading = None;
        match answer {
            Some(Ok(answer)) => {
                self.failed = None;
                self.origin = self.origin.or(answer.origin);
                if is_page {
                    self.take(answer.page);
                }
            }
            Some(Err(failure)) => {
                self.failed = Some(failure.to_string());
                self.is_changed = true;
                self.rests_until = Some(sw_panels::window_time(ctx).saturating_add(AGAIN));
            }
            None => {}
        }
    }

    /// Takes in the page after the cursor.
    fn take(&mut self, page: PacketPageOwned) {
        // a page read again from the same cursor begins with packets the list has
        let last = self.lines.last().map(|line| order(&line.packet));
        let fresh = page
            .packets
            .into_inner()
            .into_iter()
            .filter(|line| last.is_none_or(|last| order(&line.packet) > last));
        for line in fresh.take(LINES_MAX.saturating_sub(self.lines.len())) {
            self.widest = self.widest.max(line.source.len()).max(line.destination.len());
            self.lines.push(line);
        }
        self.looked_at = self.before.saturating_add(Count::new(page.looked_at.get().into()));
        self.reach = match page.next {
            Some(next) => {
                self.cursor = Some(next);
                self.before = self.looked_at;
                Reach::Part
            }
            // the cursor stays: from there the packets that come later are found
            None => Reach::End,
        };
    }

    /// Starts the read that is due, if none runs: the next page while the rows in sight are `near_end` of those read, also
    /// after an empty page, and a look at what changed. Call it once a frame, after the list was drawn.
    pub(crate) fn read_on(&mut self, api: &Api, ctx: &Context, near_end: bool) {
        if self.reading.is_some() {
            return;
        }
        if let Some(until) = self.rests_until {
            let now = sw_panels::window_time(ctx);
            if now < until {
                ctx.request_repaint_after(until.saturating_sub(now).into());
                return;
            }
            self.rests_until = None;
        }
        let wants_page = match self.reach {
            Reach::Nothing => true,
            Reach::Part => near_end,
            Reach::End => self.is_changed,
        };
        let (track, needs_origin) = (self.track, self.origin.is_none());
        if wants_page && !self.is_full() {
            let (filter, after) = (self.filter.clone(), self.cursor);
            let read = move |caller| read(caller, (track, filter.clone()), (after, PACKETS_PAGE_MAX as u16), needs_origin);
            self.reading = Some(Reading::Page(sw_panels::run(api, Spec::read("net.packets"), read)));
        } else if self.is_changed {
            let look = move |caller| read(caller, (track, String::new()), (None, 1), needs_origin);
            self.reading = Some(Reading::Look(sw_panels::run(api, Spec::read("net.packets"), look)));
        } else {
            return;
        }
        self.is_changed = false;
    }
}

/// The page of `limit` packets of `track` that pass `filter`, after the packet `after`, and the origin of their times where it
/// is needed. The origin is read after the page, so a page with packets never comes without one.
async fn read(
    api: Caller,
    (track, filter): (TrackRef, String),
    (after, limit): (Option<ItemPlace>, u16),
    needs_origin: bool,
) -> Result<Answer, Failed> {
    let page = page(&api, track, filter, after, limit).await?;
    let origin = if needs_origin { origin(&api, track).await? } else { None };
    Ok(Answer { page, origin })
}

/// The origin of the times of `track`; `None` while it has no packet.
async fn origin(api: &Caller, track: TrackRef) -> Result<Option<Origin>, Failed> {
    let first = page(api, track, String::new(), None, 1).await?.packets.first().map(|line| line.at);
    let zero = api.session().current(&api.cx()).await?.zero;
    Ok(first.map(|first| Origin { first, zero }))
}

/// The page of `limit` packets of `track` that pass `filter`, after the packet `after`.
async fn page(api: &Caller, track: TrackRef, filter: String, after: Option<ItemPlace>, limit: u16) -> Result<PacketPageOwned, Failed> {
    let filter = MaxLen::new(filter).map_err(|error| error.to_string())?;
    Ok(api.net().packets(&api.cx(), track, filter, after, limit).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{RunId, SessionTime, TrackId};
    use ww_si::{Bytes, Index, IndexFrom1, Nanos};

    const TRACK: TrackRef = TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) };

    fn place(at: i64) -> ItemPlace {
        ItemPlace {
            track: TRACK,
            at: SessionTime::new(Nanos::new(at)),
            nth: Index::new(0),
        }
    }

    fn line(at: i64) -> PacketLineOwned {
        let text = |text: &str| MaxLen::new(text.to_owned()).expect("short");
        PacketLineOwned {
            packet: place(at),
            number: IndexFrom1::try_new(at.unsigned_abs() + 1).expect("from 1"),
            at: SessionTime::new(Nanos::new(at)),
            source: text("a"),
            destination: text("b"),
            protocol: text("UDP"),
            length: Bytes::new(46),
            info: text(""),
            is_damaged: false,
        }
    }

    fn answer(at: &[i64], next: Option<i64>, looked_at: u32) -> PacketPageOwned {
        PacketPageOwned {
            packets: MaxLen::new(at.iter().copied().map(line).collect()).expect("a page"),
            next: next.map(place),
            looked_at: Count::new(looked_at),
        }
    }

    fn times(list: &PacketList) -> Vec<i64> {
        list.lines().iter().map(|line| line.packet.at.raw()).collect()
    }

    #[test]
    fn an_empty_page_with_a_next_is_not_the_end() {
        let mut list = PacketList::new(TRACK, "udp".to_owned());
        list.take(answer(&[], Some(20), 20));
        assert_eq!((list.reach(), list.cursor), (Reach::Part, Some(place(20))));
        list.take(answer(&[25], None, 10));
        assert_eq!((list.reach(), times(&list), list.looked_at().get()), (Reach::End, vec![25], 30));
    }

    #[test]
    fn packets_that_come_after_the_end_are_added_once() {
        let mut list = PacketList::new(TRACK, String::new());
        list.take(answer(&[1, 2], Some(2), 2));
        list.take(answer(&[3], None, 1));
        list.take(answer(&[3, 4], None, 2));
        assert_eq!((times(&list), list.looked_at().get()), (vec![1, 2, 3, 4], 4));
        assert_eq!((list.row_of(place(3)), list.row_of(place(9))), (Some(2), None));
    }
}
