//! The items of a track: a page of them, one in full, the one in effect at a time.

use super::{Opened, Reply, TrackHost, find, name, page_limit, tick, ticks, time, unknown, unread};
use core::cmp::Ordering;
use core::ops::Range;
use sw_actors::clipped;
use sw_api_types::{LookupError, SessionTime, TrackRef};
use sw_capture::Tick;
use sw_capture::eventfull_store::StoreError;
use sw_capture_api::{
    Detail, FIELDS_MAX, FieldOp, FieldOwned, FieldTestOwned, ITEM_DETAIL_MAX, ITEM_LINE_MAX, ITEMS_PAGE_MAX, ItemDetailOwned,
    ItemFilterOwned, ItemPageOwned, ItemPlace, ItemQueryOwned, ItemViewOwned, READ_REPLY_MAX, TrackKind, VALUE_TEXT_MAX,
};
use sw_reader::{ItemField, ItemValue, PlacedItem};
use sw_session_host::calls::invalid;
use ww_api::prelude::MaxLen;
use ww_si::units::{Byte, Item};
use ww_si::{Count, Index};

/// Most bytes the parts of a reply around its items take as JSON.
pub(super) const ENVELOPE_JSON_MAX: usize = 1024;
/// Most bytes one item takes as JSON, past which its fields are cut: an item with its payload in hex still fits a
/// reply.
const ITEM_JSON_MAX: usize = READ_REPLY_MAX - ENVELOPE_JSON_MAX - 2 * ITEM_DETAIL_MAX;
/// Bytes of an item as JSON without its texts, at most: its place, its lasting reference, its times, the names of all.
pub(super) const ITEM_FRAME_JSON: usize = 640;
/// Bytes of a field as JSON without its texts.
const FIELD_FRAME_JSON: usize = 24;
/// The name of the field that tells how far off the value of an item may be (TL-387).
const UNCERTAINTY_FIELD: &str = "uncertainty";

/// A page of the items of a track, as `query` asks.
pub fn page(session: &impl TrackHost, query: &ItemQueryOwned) -> Reply<ItemPageOwned> {
    let limit = page_limit(0, query.limit, ITEMS_PAGE_MAX)?;
    if query.after.is_some_and(|after| after.track != query.track) {
        return Err(invalid(0, "the cursor is of another track"));
    }
    if query.filter.field.as_ref().is_some_and(|test| matches!(test.op, FieldOp::Unknown(_))) {
        return Err(invalid(0, "a comparison of a later version"));
    }
    let placed = find(session, query.track)?;
    let opened = Opened::new(&placed)?;
    let range = ticks(query.range);
    let page = Page::new(limit, query.after);
    if passes_all(&query.filter) {
        return opened.every_item(&range, query.detail, page).map_err(|e| unread(&e));
    }
    opened.scannable(&range)?;
    opened.passing_items(&range, query, page).map_err(|e| unread(&e))
}

/// The item at `place` in full.
pub fn item(session: &impl TrackHost, place: ItemPlace) -> Reply<ItemDetailOwned> {
    let placed = find(session, place.track)?;
    let opened = Opened::new(&placed)?;
    let found = opened.reader.item(tick(place.at), place.nth.get()).map_err(|e| unread(&e))?;
    let found = found.ok_or_else(|| unknown(LookupError::UnknownItem))?;
    let (view, _) = opened.view(&found, &opened.decoder.decode(&found), Detail::Fields);
    let size = u32::try_from(found.payload.len()).unwrap_or(u32::MAX);
    let mut payload = found.payload;
    payload.truncate(ITEM_DETAIL_MAX);
    let payload = MaxLen::new(payload).expect("cut to ITEM_DETAIL_MAX");
    Ok(ItemDetailOwned { view, payload, payload_size: Count::<Byte, u32>::new(size) })
}

/// The item of `track` in effect at `at`.
pub fn value_at(session: &impl TrackHost, track: TrackRef, at: SessionTime) -> Reply<Option<ItemViewOwned>> {
    let placed = find(session, track)?;
    let opened = Opened::new(&placed)?;
    let found = opened.reader.last_at(tick(at)).map_err(|e| unread(&e))?;
    let Some(item) = found else { return Ok(None) };
    let mut view = opened.view(&item, &opened.decoder.decode(&item), Detail::Fields).0;
    if let Some(held) = opened.held_signals(tick(at)).map_err(|e| unread(&e))? {
        view.line = MaxLen::new(held.line).expect("clipped to ITEM_LINE_MAX");
        view.fields = Some(MaxLen::new(held.fields).expect("at most FIELDS_MAX"));
    }
    Ok(Some(view))
}

/// What the signals of a bank are at a time: each signal a field, in the order of the bank.
pub(super) struct HeldSignals {
    /// `name=value` of each, as many as a line has room for.
    pub(super) line: String,
    /// At most [FIELDS_MAX].
    fields: Vec<FieldOwned>,
}

/// The items of a page so far.
struct Page {
    /// The start and place of the item the page comes after.
    after: Option<(Tick, u64)>,
    items: Vec<ItemViewOwned>,
    /// Bytes of JSON left.
    room: usize,
    limit: usize,
    /// An item that belongs on the next page was seen.
    more: bool,
}

impl Page {
    fn new(limit: usize, after: Option<ItemPlace>) -> Self {
        Self {
            after: after.map(|after| (tick(after.at), after.nth.get())),
            items: Vec::new(),
            room: READ_REPLY_MAX - ENVELOPE_JSON_MAX,
            limit,
            more: false,
        }
    }

    /// Whether `item` comes after the items of the pages before.
    fn reaches(&self, item: &PlacedItem) -> bool {
        self.after.is_none_or(|after| (item.start, item.nth) > after)
    }

    /// The page as answered, of `in_range` items that pass the filter.
    fn finish(self, in_range: Count<Item, u64>) -> ItemPageOwned {
        let next = self.items.last().filter(|_| self.more).map(|item| item.item);
        ItemPageOwned {
            items: MaxLen::new(self.items).expect("at most ITEMS_PAGE_MAX"),
            next,
            in_range,
        }
    }

    /// Takes the next item, with the bytes it takes as JSON, or notes that it has no room.
    fn take(&mut self, view: impl FnOnce() -> (ItemViewOwned, usize)) {
        if self.items.len() >= self.limit {
            self.more = true;
            return;
        }
        let (view, size) = view();
        match self.room.checked_sub(size) {
            Some(room) => {
                self.room = room;
                self.items.push(view);
            }
            None => self.more = true,
        }
    }
}

impl Opened<'_> {
    /// What the signals of the track are at `at`; `None` for a track that is no bank. One change says the level of one signal
    /// alone, and the others hold theirs.
    pub(super) fn held_signals(&self, at: Tick) -> Result<Option<HeldSignals>, StoreError> {
        if !self.reader.is_bank() {
            return Ok(None);
        }
        let held = self.reader.held_signals(at, Count::new(u32::try_from(FIELDS_MAX).unwrap_or(u32::MAX)))?;
        let (mut lines, mut fields) = (Vec::new(), Vec::new());
        for item in &held {
            let value = self.decoder.decode(item);
            lines.push(value.line());
            let text = value.fields().iter().find(|field| field.name == "value").map(ItemField::text).unwrap_or_default();
            fields.push(FieldOwned {
                name: name(value.type_name()),
                value: MaxLen::new(clipped(&text, VALUE_TEXT_MAX)).expect("clipped to VALUE_TEXT_MAX"),
            });
        }
        Ok(Some(HeldSignals { line: clipped(&lines.join(" "), ITEM_LINE_MAX), fields }))
    }

    /// The page of the items of `range`, read from its cursor on.
    fn every_item(&self, range: &Range<Tick>, detail: Detail, mut page: Page) -> Result<ItemPageOwned, StoreError> {
        let from = page.after.map_or(range.start, |(at, _)| at.max(range.start));
        for item in self.reader.items(&(from..range.end))? {
            let item = item?;
            if page.reaches(&item) {
                page.take(|| self.view(&item, &self.decoder.decode(&item), detail));
            }
            if page.more {
                break;
            }
        }
        Ok(page.finish(self.reader.count(range)?))
    }

    /// The page of the items of `range` that pass the filter of `query`, each item read to count them.
    fn passing_items(&self, range: &Range<Tick>, query: &ItemQueryOwned, mut page: Page) -> Result<ItemPageOwned, StoreError> {
        let mut passing = 0_u64;
        for item in self.reader.items(range)? {
            let item = item?;
            let value = self.decoder.decode(&item);
            if !passes(&query.filter, &value) {
                continue;
            }
            passing += 1;
            if page.reaches(&item) && !page.more {
                page.take(|| self.view(&item, &value, query.detail));
            }
        }
        Ok(page.finish(Count::new(passing)))
    }

    /// `item`, decoded as `value`, as a page shows it, and at most how many bytes that takes as JSON.
    pub fn view(&self, item: &PlacedItem, value: &ItemValue<'_>, detail: Detail) -> (ItemViewOwned, usize) {
        let told = self.told_uncertainty(item, value);
        let line = told.as_ref().map_or_else(|| value.line(), |(line, _)| line.clone());
        let line = clipped(&line, ITEM_LINE_MAX);
        let mut size = ITEM_FRAME_JSON + json_len(&line);
        let fields = matches!(detail, Detail::Fields).then(|| {
            let mut fields = Vec::new();
            let flagged = ItemField::of_flags(item.flags);
            let own = value.fields();
            let own = own.iter().chain(&flagged).map(field_view);
            for field in own.chain(told.map(|(_, words)| uncertainty_field(&words))).take(FIELDS_MAX) {
                let with = size + FIELD_FRAME_JSON + json_len(&field.name) + json_len(&field.value);
                if with > ITEM_JSON_MAX {
                    break;
                }
                size = with;
                fields.push(field);
            }
            MaxLen::new(fields).expect("at most FIELDS_MAX")
        });
        let place = ItemPlace {
            track: self.info.track,
            at: time(item.start),
            nth: Index::new(item.nth),
        };
        let end = (self.info.kind == TrackKind::Spans).then(|| time(item.end));
        let line = MaxLen::new(line).expect("clipped to ITEM_LINE_MAX");
        (
            ItemViewOwned {
                item: place,
                lasting: item.lasting,
                at: place.at,
                end,
                line,
                fields,
            },
            size,
        )
    }
}

/// The field that tells how far off an item's value may be, in `words`.
fn uncertainty_field(words: &str) -> FieldOwned {
    FieldOwned {
        name: name(UNCERTAINTY_FIELD),
        value: MaxLen::new(clipped(words, VALUE_TEXT_MAX)).expect("clipped to VALUE_TEXT_MAX"),
    }
}

fn field_view(field: &ItemField) -> FieldOwned {
    let value = clipped(&field.text(), VALUE_TEXT_MAX);
    FieldOwned {
        name: name(&field.name),
        value: MaxLen::new(value).expect("clipped to VALUE_TEXT_MAX"),
    }
}

/// The bytes `text` takes in a JSON string, at most.
pub(super) fn json_len(text: &str) -> usize {
    let escaped = |byte: u8| match byte {
        b'"' | b'\\' => 2,
        0..0x20 => 6,
        _ => 1,
    };
    text.bytes().map(escaped).sum()
}

fn passes_all(filter: &ItemFilterOwned) -> bool {
    filter.types.is_empty() && filter.text.is_none() && filter.field.is_none()
}

pub fn passes(filter: &ItemFilterOwned, value: &ItemValue<'_>) -> bool {
    let typed = || {
        let own = name(value.type_name());
        filter.types.is_empty() || filter.types.iter().any(|name| name.as_str() == own.as_str())
    };
    typed()
        && filter.text.as_ref().is_none_or(|text| value.line().contains(text.as_str()))
        && filter.field.as_ref().is_none_or(|test| meets(test, value))
}

/// Whether a field of `value` by the test's name meets it; an item without that field does not.
fn meets(test: &FieldTestOwned, value: &ItemValue<'_>) -> bool {
    let fields = value.fields();
    let Some(field) = fields.iter().find(|field| field.name == test.field.as_str()) else {
        return false;
    };
    let wanted = test.value.as_str();
    let equal = || field.text() == wanted || field.compare(wanted) == Some(Ordering::Equal);
    match test.op {
        FieldOp::Eq => equal(),
        FieldOp::Ne => !equal(),
        FieldOp::Lt => field.compare(wanted) == Some(Ordering::Less),
        FieldOp::Gt => field.compare(wanted) == Some(Ordering::Greater),
        FieldOp::Contains => field.text().contains(wanted),
        FieldOp::Unknown(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{RunId, TrackId};

    /// The track of the pages; no store is read.
    fn track() -> TrackRef {
        let run = RunId { record: [1; 16], nonce: 1 };
        TrackRef { run, track: TrackId(1) }
    }

    fn view(at: i64) -> ItemViewOwned {
        let place = ItemPlace { track: track(), at: time(Tick(at)), nth: Index::new(0) };
        ItemViewOwned {
            item: place,
            lasting: None,
            at: place.at,
            end: None,
            line: MaxLen::new("x".to_owned()).expect("short"),
            fields: None,
        }
    }

    #[test]
    fn a_page_ends_before_the_item_its_reply_has_no_room_for() {
        let mut page = Page::new(10, None);
        let room = page.room;
        page.take(|| (view(1), room - 5));
        page.take(|| (view(2), 5));
        page.take(|| (view(3), 1));
        let page = page.finish(Count::new(3));
        let starts: Vec<_> = page.items.iter().map(|item| item.at.raw()).collect();
        assert_eq!(starts, [1, 2], "the first two fill the reply");
        assert_eq!(page.next.map(|item| item.at.raw()), Some(2), "the next page goes on after the last one taken");
    }

    #[test]
    fn a_text_takes_no_more_json_than_counted() {
        for text in ["plain", "a \"quoted\" \\ one", "\u{1}\n\t", "µA ✓"] {
            let json = serde_json::to_string(text).expect("a text is JSON");
            assert!(json.len() <= json_len(text) + 2, "{json} with its quotes");
        }
    }
}
