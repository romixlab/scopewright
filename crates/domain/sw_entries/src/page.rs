//! A page of entries: those a query finds, in its order.

use crate::Entries;
use crate::facts::Facts;
use crate::index::{Known, Shape};
use core::cmp::Reverse;
use eventfull_core::RunId;
use eventfull_store::Store;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::DataPathOwned;
use sw_data_api::{
    DATA_REPLY_MAX, DataError, ENTRIES_PAGE_MAX, EntryInfoOwned, EntryKindOwned, EntryPageOwned, EntryQueryOwned, EntrySort,
    EntryStateOwned, KindFilter, OldItems, PathError, WallTime,
};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count};

/// Most bytes of an entry as JSON, without its texts.
const ENTRY_JSON_MAX: usize = 320;
/// Most bytes of a page as JSON around its entries, the path of `next` among them.
const PAGE_JSON_MAX: usize = 8 * 1024;

/// An entry the query found.
pub(crate) enum Found {
    /// At a path of the store.
    Kept(Arc<str>, Arc<Known>),
    /// Told by the caller.
    Other(EntryInfoOwned),
}

impl Found {
    fn path(&self) -> &str {
        match self {
            Self::Kept(path, _) => path,
            Self::Other(info) => info.path.0.as_str(),
        }
    }

    fn changed(&self) -> WallTime {
        match self {
            Self::Kept(_, known) => known.changed,
            Self::Other(info) => info.changed,
        }
    }
}

/// What the project's older runs say of a source: whether it was replaced.
pub(crate) struct Runs {
    /// Those that a path names now.
    now: BTreeSet<RunId>,
    /// Those that a path names or named.
    ever: BTreeSet<RunId>,
}

pub(crate) fn page(
    entries: &Entries,
    store: &Arc<Store>,
    query: &EntryQueryOwned,
    after: Option<&str>,
    others: Vec<EntryInfoOwned>,
) -> Result<EntryPageOwned, DataError> {
    let mut found = found(entries, store, query, others);
    order(entries, store, query.sort, &mut found);
    let from = match after {
        None => 0,
        Some(after) if matches!(query.sort, EntrySort::Newest | EntrySort::Largest) => {
            let at = found.iter().position(|one| one.path() == after);
            at.ok_or(DataError::Path { why: PathError::NothingThere })?.saturating_add(1)
        }
        Some(after) => found.partition_point(|one| one.path() <= after),
    };
    let mut rest = found.into_iter().skip(from);
    let mut listed: Vec<EntryInfoOwned> = Vec::new();
    let mut runs = None;
    let mut takes = PAGE_JSON_MAX;
    let mut is_cut = false;
    let mut left_out = 0_u64;
    for one in rest.by_ref() {
        let info = info(entries, store, one, &mut runs);
        takes = takes.saturating_add(json_max(&info));
        if listed.len() == ENTRIES_PAGE_MAX || (takes > DATA_REPLY_MAX && !listed.is_empty()) {
            is_cut = true;
            left_out = 1;
            break;
        }
        listed.push(info);
    }
    left_out = left_out.saturating_add(rest.count() as u64);
    let next = listed.last().filter(|_| is_cut).map(|last| last.path.clone());
    Ok(EntryPageOwned {
        entries: MaxLen::new(listed).expect("a page ends at ENTRIES_PAGE_MAX"),
        left_out: Count::new(left_out),
        next,
        old: OldItems::default(),
    })
}

/// The entries that `query` finds, in no order.
fn found(entries: &Entries, store: &Arc<Store>, query: &EntryQueryOwned, others: Vec<EntryInfoOwned>) -> Vec<Found> {
    let text = query.text.as_ref().map(|text| text.to_lowercase()).filter(|text| !text.is_empty());
    let folder = query.under.as_ref().map(|under| format!("{}/", under.0.trim_end_matches('/')));
    let is_under = |path: &str| folder.as_ref().is_none_or(|folder| path.starts_with(folder));
    let others = others.into_iter().filter(|other| {
        let path = other.path.0.as_str();
        is_under(path) && is_of(query.kind, &other.kind) && text.as_ref().is_none_or(|text| path.to_lowercase().contains(text))
    });
    let mut found: Vec<Found> = others.map(Found::Other).collect();
    if query.kind.is_none_or(|kind| matches!(kind, KindFilter::Datasets | KindFilter::Recipes)) {
        let is_asked = |known: &Known| {
            let kind = if matches!(known.shape, Shape::Recipe { .. }) {
                KindFilter::Recipes
            } else {
                KindFilter::Datasets
            };
            query.kind.is_none_or(|asked| asked == kind)
        };
        entries.with(store, |held| {
            let kept = held.index.iter();
            let kept = kept.filter(|(path, known)| is_asked(known) && is_under(path) && text.as_ref().is_none_or(|text| known.holds(text)));
            found.extend(kept.map(|(path, known)| Found::Kept(Arc::clone(path), Arc::clone(known))));
        });
    }
    found
}

/// Whether an entry of `kind` is among those `asked` for.
fn is_of(asked: Option<KindFilter>, kind: &EntryKindOwned) -> bool {
    let Some(asked) = asked else { return true };
    match kind {
        EntryKindOwned::Table { .. } | EntryKindOwned::Grid { .. } => asked == KindFilter::Datasets,
        EntryKindOwned::File { media_type } if media_type.starts_with("image/") => asked == KindFilter::Pictures,
        EntryKindOwned::File { .. } => asked == KindFilter::Files,
        EntryKindOwned::Script { .. } => asked == KindFilter::Scripts,
        EntryKindOwned::Setting => asked == KindFilter::Settings,
        EntryKindOwned::Recipe { .. } => asked == KindFilter::Recipes,
        EntryKindOwned::Unknown(_) => false,
    }
}

fn order(entries: &Entries, store: &Arc<Store>, sort: EntrySort, found: &mut [Found]) {
    found.sort_by(|one, other| one.path().cmp(other.path()));
    // the paths decide between equals, as these sorts keep their order
    match sort {
        EntrySort::Newest => found.sort_by_key(|one| Reverse(one.changed())),
        EntrySort::Largest => found.sort_by_cached_key(|one| {
            Reverse(match one {
                Found::Kept(path, known) => entries.facts(store, path, known).size,
                Found::Other(info) => info.size,
            })
        }),
        EntrySort::Path | EntrySort::Unknown(_) => {}
    }
}

pub(crate) fn info(entries: &Entries, store: &Arc<Store>, one: Found, runs: &mut Option<Runs>) -> EntryInfoOwned {
    let (path, known) = match one {
        Found::Other(info) => return info,
        Found::Kept(path, known) => (path, known),
    };
    let Facts { kind, state, size, sources } = entries.facts(store, &path, &known);
    let is_replaced = !sources.is_empty() && {
        let runs = runs.get_or_insert_with(|| Runs::of(entries, store));
        sources.iter().any(|source| runs.is_replaced(*source))
    };
    // a recipe that was changed, or a table that grew, makes its result stale too
    let is_stale = is_replaced || (known.run.is_some() && sw_recipes::stale(store, &path).is_some());
    EntryInfoOwned {
        path: DataPathOwned(short(&path)),
        kind,
        size: Bytes::new(size.get()),
        state,
        is_stale,
        // no project keeps on which PC an entry was made: "no" would vouch for one that a stranger sent
        is_from_outside: None,
        by: known.by,
        by_name: store.actor_name(known.by).map(|name| short(&name)),
        changed: known.changed,
    }
}

impl Runs {
    pub(crate) fn of(entries: &Entries, store: &Arc<Store>) -> Self {
        let now = entries.with(store, |held| held.index.iter().filter_map(|(_, known)| known.run).collect());
        Self { now, ever: store.runs_of_paths() }
    }

    /// Whether `source` was the data of an entry that has other data now, or is gone.
    pub(crate) fn is_replaced(&self, source: RunId) -> bool {
        self.ever.contains(&source) && !self.now.contains(&source)
    }
}

/// The start of `text` that fits, cut at a character's end. A path of the store is never cut: it is as short as one here.
pub(crate) fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    let start = text.get(..text.floor_char_boundary(MAX)).unwrap_or_default();
    MaxLen::new(start.to_owned()).expect("cut to MAX")
}

/// Most bytes `info` takes as JSON.
fn json_max(info: &EntryInfoOwned) -> usize {
    let why = match &info.state {
        EntryStateOwned::Damaged { why } => why.as_str(),
        _ => "",
    };
    let media_type = match &info.kind {
        EntryKindOwned::File { media_type } => media_type.as_str(),
        _ => "",
    };
    let name = info.by_name.as_ref().map_or("", |name| name.as_str());
    // a character that steers is written as six, a quote as two
    let texts = [info.path.0.as_str(), why, media_type, name].into_iter().flat_map(str::bytes);
    texts.map(|byte| if byte < 0x20 { 6 } else { 2 }).sum::<usize>().saturating_add(ENTRY_JSON_MAX)
}
