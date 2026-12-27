//! The bus's I2C lane as "Last" reads it: the transactions that came since the last look, whoever sent them, through
//! `capture.tracks`, `capture.items` and `capture.item` (I2C-4).
//!
//! A long recording is not read from its start: the first look takes the last [LOOK_MAX] of a track, and so does one
//! that finds more than that new.

use sw_api::Caller;
use sw_api::sw_api_types::{SessionTime, SourceRefOwned, TimeRange, TrackRef};
use sw_api::sw_capture_api::{
    Detail, ITEM_LINE_MAX, ITEMS_PAGE_MAX, ItemFilterOwned, ItemPageOwned, ItemPlace, ItemQueryOwned, ItemViewOwned, TRACKS_PAGE_MAX,
    TrackFilterOwned, TrackKind,
};
use sw_api::sw_items::i2c::{I2C_LABEL, I2cCallOwned};
use sw_i2c::sent::call_of_line;
use sw_panels::Failed;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Most transactions of a track one look takes; the older ones stay on the timeline alone.
const LOOK_MAX: Count<Item, u64> = Count::new(2_000);
/// Most pages of items one look reads of a track: a page of long lines holds fewer than [ITEMS_PAGE_MAX].
const ITEM_PAGES_MAX: usize = 40;
/// Most pages of tracks one look lists.
const TRACK_PAGES_MAX: usize = 32;
/// Most tracks of the bus one look reads, the newest runs first: a run has one.
const TRACKS_MAX: usize = 16;
/// Most halvings of a range of session time, whose ends are 64 bits of nanoseconds.
const HALVINGS_MAX: usize = 64;
/// A line of this many bytes may have been cut: a character has at most 4.
const MAYBE_CUT: usize = ITEM_LINE_MAX - 3;

/// The earliest and the latest session time.
const FIRST: SessionTime = SessionTime::new(Nanos::new(i64::MIN));
const LAST: SessionTime = SessionTime::new(Nanos::new(i64::MAX));

/// A transaction on the lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Moved {
    pub(crate) track: TrackRef,
    /// When it was sent.
    pub(crate) at: SessionTime,
    pub(crate) call: I2cCallOwned,
}

/// How far a track was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Seen {
    pub(crate) track: TrackRef,
    /// The last item read; none on a track that had none.
    last: Option<ItemPlace>,
}

/// What a look at the lane found.
#[derive(Debug, Default)]
pub(crate) struct News {
    /// The tracks there are and how far they are read now.
    pub(crate) seen: Vec<Seen>,
    /// The transactions that are new, by rising time.
    pub(crate) moved: Vec<Moved>,
    /// Older ones were left out.
    pub(crate) is_cut: bool,
    /// More came meanwhile than one look takes.
    pub(crate) is_behind: bool,
}

/// Looks at the lane of the bus `source` for what came after `seen`.
pub(crate) async fn look(api: Caller, source: SourceRefOwned, seen: Vec<Seen>) -> Result<News, Failed> {
    let mut tracks = tracks(&api, &source).await?;
    let mut news = News { is_cut: tracks.len() > TRACKS_MAX, ..News::default() };
    // the runs are listed oldest first
    tracks.reverse();
    tracks.truncate(TRACKS_MAX);
    for track in tracks {
        let before = seen.iter().find(|seen| seen.track == track).and_then(|seen| seen.last);
        let tail = tail(&api, track, before).await?;
        news.is_cut |= tail.is_cut;
        news.is_behind |= tail.is_behind;
        news.seen.push(Seen { track, last: tail.items.last().map(|view| view.item).or(before) });
        for view in &tail.items {
            news.moved.extend(moved(&api, view).await?);
        }
    }
    news.moved.sort_by_key(|moved| moved.at.raw());
    Ok(news)
}

/// The I2C tracks of `source`, the oldest run first.
async fn tracks(api: &Caller, source: &SourceRefOwned) -> Result<Vec<TrackRef>, Failed> {
    let label = MaxLen::new(I2C_LABEL.to_owned()).map_err(|e| Failed::new(format!("the lane's name: {e}")))?;
    let filter = TrackFilterOwned { tape: None, source: Some(source.clone()), name: Some(label) };
    let limit = u16::try_from(TRACKS_PAGE_MAX).unwrap_or(u16::MAX);
    let mut tracks = Vec::new();
    let mut after = None;
    for _page in 0..TRACK_PAGES_MAX {
        let page = api.capture().tracks(&api.cx(), filter.clone(), after, limit).await?;
        // what was computed from the lane, or read of it by a timer, is another track of the same source
        let lanes = page.tracks.iter().filter(|info| info.kind == TrackKind::Spans && info.computed_from.is_empty());
        tracks.extend(lanes.map(|info| info.track));
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    Ok(tracks)
}

/// The last items of a track after a place.
struct Tail {
    items: Vec<ItemViewOwned>,
    is_cut: bool,
    is_behind: bool,
}

/// The items of `track` after `before`, or the last [LOOK_MAX] of them.
async fn tail(api: &Caller, track: TrackRef, before: Option<ItemPlace>) -> Result<Tail, Failed> {
    let mut from = before.map_or(FIRST, |place| place.at);
    let mut page = page(api, track, (from, before), ITEMS_PAGE_MAX).await?;
    let is_cut = page.in_range > LOOK_MAX;
    if is_cut {
        from = start_of_tail(api, track, from).await?;
        page = self::page(api, track, (from, before.filter(|place| place.at >= from)), ITEMS_PAGE_MAX).await?;
    }
    let mut items = Vec::new();
    let mut next = page.next;
    items.extend(page.items.into_inner());
    for _page in 1..ITEM_PAGES_MAX {
        let Some(after) = next else { break };
        let page = self::page(api, track, (from, Some(after)), ITEMS_PAGE_MAX).await?;
        next = page.next;
        items.extend(page.items.into_inner());
    }
    Ok(Tail { items, is_cut, is_behind: next.is_some() })
}

/// A time after `from` with between half of [LOOK_MAX] and [LOOK_MAX] items of `track` after it. A page tells how many
/// a range holds without reading them, so the range is halved until it fits.
async fn start_of_tail(api: &Caller, track: TrackRef, from: SessionTime) -> Result<SessionTime, Failed> {
    let Some(last) = api.capture().value_at(&api.cx(), track, LAST).await? else {
        return Ok(from);
    };
    let enough = Count::new(LOOK_MAX.get() / 2);
    let (mut low, mut high) = (from.raw(), last.item.at.raw());
    for _halving in 0..HALVINGS_MAX {
        let middle = low.midpoint(high);
        if middle <= low || middle >= high {
            break;
        }
        let at = SessionTime::new(Nanos::new(middle));
        let held = page(api, track, (at, None), 1).await?.in_range;
        if held > LOOK_MAX {
            low = middle;
        } else if held < enough {
            high = middle;
        } else {
            return Ok(at);
        }
    }
    Ok(SessionTime::new(Nanos::new(high)))
}

/// One page of the items of `track` from a time on, after an item, at most `limit`.
async fn page(
    api: &Caller,
    track: TrackRef,
    (from, after): (SessionTime, Option<ItemPlace>),
    limit: usize,
) -> Result<ItemPageOwned, Failed> {
    let query = ItemQueryOwned {
        track,
        range: TimeRange { start: from, end: LAST },
        filter: ItemFilterOwned { types: MaxLen::default(), text: None, field: None },
        after,
        limit: u16::try_from(limit).unwrap_or(u16::MAX),
        detail: Detail::Line,
    };
    Ok(api.capture().items(&api.cx(), query).await?)
}

/// The transaction `view` shows, read whole where its line leaves something out; `None` for an item of a later version.
async fn moved(api: &Caller, view: &ItemViewOwned) -> Result<Option<Moved>, Failed> {
    let start = Nanos::new(view.at.raw());
    let end = view.end.map_or(start, |end| Nanos::new(end.raw()));
    let line = Some(view.line.as_str()).filter(|line| line.len() < MAYBE_CUT);
    let call = match line.and_then(|line| call_of_line(line, start, end)) {
        Some(call) => Some(call),
        None => {
            let whole = api.capture().item(&api.cx(), view.item).await?;
            I2cCallOwned::from_ww_bytes_owned(&whole.payload).ok()
        }
    };
    Ok(call.map(|call| Moved { track: view.item.track, at: view.at, call }))
}
