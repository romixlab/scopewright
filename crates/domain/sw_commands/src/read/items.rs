//! The items of a track: a page of them, one in full, the one in effect at a time.

use super::{Opened, Reply, name, page_limit, tick, ticks, time, unknown, unread};
use crate::calls::invalid;
use crate::shared::Shared;
use core::cmp::Ordering;
use sw_actors::clipped;
use sw_api_types::{LookupError, SessionTime, TrackRef};
use sw_capture::{ItemField, ItemValue, PlacedItem};
use sw_capture_api::{
    Detail, FIELDS_MAX, FieldOp, FieldOwned, FieldTestOwned, ITEM_DETAIL_MAX, ITEM_LINE_MAX, ITEMS_PAGE_MAX, ItemDetailOwned,
    ItemFilterOwned, ItemPageOwned, ItemPlace, ItemQueryOwned, ItemViewOwned, READ_REPLY_MAX, TrackKind, VALUE_TEXT_MAX,
};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index, units::Byte};

/// Most bytes the parts of a reply around its items take as JSON.
const ENVELOPE_JSON_MAX: usize = 1024;
/// Most bytes one item takes as JSON, past which its fields are cut: an item with its payload in hex still fits a
/// reply.
const ITEM_JSON_MAX: usize = READ_REPLY_MAX - ENVELOPE_JSON_MAX - 2 * ITEM_DETAIL_MAX;
/// Bytes of an item as JSON without its texts, at most: its place, its lasting reference, its times, the names of all.
const ITEM_FRAME_JSON: usize = 640;
/// Bytes of a field as JSON without its texts.
const FIELD_FRAME_JSON: usize = 24;

/// A page of the items of a track, as `query` asks.
pub(crate) fn page(shared: &Shared, query: &ItemQueryOwned) -> Reply<ItemPageOwned> {
    let limit = page_limit(0, query.limit, ITEMS_PAGE_MAX)?;
    if query.after.is_some_and(|after| after.track != query.track) {
        return Err(invalid(0, "the cursor is of another track"));
    }
    if query.filter.field.as_ref().is_some_and(|test| matches!(test.op, FieldOp::Unknown(_))) {
        return Err(invalid(0, "a comparison of a later version"));
    }
    let opened = Opened::new(shared, query.track)?;
    let range = ticks(query.range);
    let every = passes_all(&query.filter);
    let mut page = Page {
        items: Vec::new(),
        room: READ_REPLY_MAX - ENVELOPE_JSON_MAX,
        limit,
        more: false,
    };
    let mut in_range = 0_u64;
    let from = match query.after {
        // Without a filter the items before the cursor need not be read.
        Some(after) if every => tick(after.at).max(range.start)..range.end,
        _ => range.clone(),
    };
    if every {
        in_range = opened.reader.count(&range).map_err(|e| unread(&e))?;
    } else {
        opened.scannable(&range)?;
    }
    for item in opened.reader.items(&from).map_err(|e| unread(&e))? {
        let item = item.map_err(|e| unread(&e))?;
        let value = opened.decoder.decode(&item.payload);
        if !every {
            if !passes(&query.filter, &value) {
                continue;
            }
            in_range += 1;
        }
        let before = query.after.is_some_and(|after| (item.start, item.nth) <= (tick(after.at), after.nth.get()));
        if before || page.more {
            continue;
        }
        page.take(|| opened.view(&item, &value, query.detail));
        if page.more && every {
            break;
        }
    }
    let next = page.items.last().filter(|_| page.more).map(|item| item.item);
    let items = MaxLen::new(page.items).expect("at most ITEMS_PAGE_MAX");
    Ok(ItemPageOwned { items, next, in_range: Count::new(in_range) })
}

/// The item at `place` in full.
pub(crate) fn item(shared: &Shared, place: ItemPlace) -> Reply<ItemDetailOwned> {
    let opened = Opened::new(shared, place.track)?;
    let found = opened.reader.item(tick(place.at), place.nth.get()).map_err(|e| unread(&e))?;
    let found = found.ok_or_else(|| unknown(LookupError::UnknownItem))?;
    let (view, _) = opened.view(&found, &opened.decoder.decode(&found.payload), Detail::Fields);
    let size = u32::try_from(found.payload.len()).unwrap_or(u32::MAX);
    let mut payload = found.payload;
    payload.truncate(ITEM_DETAIL_MAX);
    let payload = MaxLen::new(payload).expect("cut to ITEM_DETAIL_MAX");
    Ok(ItemDetailOwned { view, payload, payload_size: Count::<Byte, u32>::new(size) })
}

/// The item of `track` in effect at `at`.
pub(crate) fn value_at(shared: &Shared, track: TrackRef, at: SessionTime) -> Reply<Option<ItemViewOwned>> {
    let opened = Opened::new(shared, track)?;
    let found = opened.reader.last_at(tick(at)).map_err(|e| unread(&e))?;
    Ok(found.map(|item| opened.view(&item, &opened.decoder.decode(&item.payload), Detail::Fields).0))
}

/// The items of a page so far.
struct Page {
    items: Vec<ItemViewOwned>,
    /// Bytes of JSON left.
    room: usize,
    limit: usize,
    /// An item that belongs on the next page was seen.
    more: bool,
}

impl Page {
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

impl Opened {
    /// `item`, decoded as `value`, as a page shows it, and at most how many bytes that takes as JSON.
    fn view(&self, item: &PlacedItem, value: &ItemValue<'_>, detail: Detail) -> (ItemViewOwned, usize) {
        let line = clipped(&value.line(), ITEM_LINE_MAX);
        let mut size = ITEM_FRAME_JSON + json_len(&line);
        let fields = matches!(detail, Detail::Fields).then(|| {
            let mut fields = Vec::new();
            for field in value.fields().iter().take(FIELDS_MAX) {
                let field = field_view(field);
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

fn field_view(field: &ItemField) -> FieldOwned {
    let value = clipped(&field.text(), VALUE_TEXT_MAX);
    FieldOwned {
        name: name(&field.name),
        value: MaxLen::new(value).expect("clipped to VALUE_TEXT_MAX"),
    }
}

/// The bytes `text` takes in a JSON string, at most.
fn json_len(text: &str) -> usize {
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

fn passes(filter: &ItemFilterOwned, value: &ItemValue<'_>) -> bool {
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
