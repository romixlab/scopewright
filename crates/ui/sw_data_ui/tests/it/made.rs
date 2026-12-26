//! Made answers of `data.list`: a project with an entry of each group, held to the query as the session is.

use std::sync::Arc;
use sw_api::sw_api_types::{ActorId, DataPathOwned, DataPlaceOwned};
use sw_api::sw_data_api::{EntryInfoOwned, EntryKindOwned, EntryPageOwned, EntrySort, EntryStateOwned, OldItems, WallTime};
use sw_api::sw_script_api::{ScriptId, ScriptRevision, ScriptUse};
use sw_data_ui::ReadEntries;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Nanos};

/// The number of the script in [entries].
pub(crate) const SCRIPT: ScriptId = ScriptId(5);

pub(crate) fn entry(path: &str, kind: EntryKindOwned, size: u64) -> EntryInfoOwned {
    EntryInfoOwned {
        path: DataPathOwned(MaxLen::new(path.to_owned()).expect("short")),
        kind,
        size: Bytes::new(size),
        state: EntryStateOwned::Whole,
        is_stale: false,
        is_from_outside: false,
        by: ActorId(1),
        by_name: Some(MaxLen::new("roman".to_owned()).expect("short")),
        changed: WallTime::new(Nanos::new(i64::try_from(size).expect("small"))),
    }
}

pub(crate) fn table(rows: u64) -> EntryKindOwned {
    EntryKindOwned::Table { rows: Count::new(rows), columns: Count::new(3) }
}

fn file(media_type: &str) -> EntryKindOwned {
    EntryKindOwned::File { media_type: MaxLen::new(media_type.to_owned()).expect("short") }
}

/// An entry of each group, and one with each mark.
pub(crate) fn entries() -> Vec<EntryInfoOwned> {
    let script = EntryKindOwned::Script {
        script: SCRIPT,
        used_as: ScriptUse::Program,
        revision: ScriptRevision(1),
    };
    let damaged = EntryStateOwned::Damaged {
        why: MaxLen::new("block 3 does not read".to_owned()).expect("short"),
    };
    vec![
        EntryInfoOwned {
            is_stale: true,
            ..entry("data/sweeps/efficiency", table(401), 9_000)
        },
        EntryInfoOwned {
            state: EntryStateOwned::Growing,
            ..entry("data/sweeps/gain", table(12), 800)
        },
        EntryInfoOwned { state: damaged, ..entry("data/ripple", table(64), 2_000) },
        EntryInfoOwned {
            is_from_outside: true,
            by_name: None,
            ..entry("files/photos/setup.jpg", file("image/jpeg"), 2_100_000)
        },
        entry("files/limits.pdf", file("application/pdf"), 310_000),
        entry("files/first run.md", file("text/markdown"), 600),
        entry("scripts/burn-in", script, 1_200),
        entry("settings/timeline.fold_lanes", EntryKindOwned::Setting, 4),
    ]
}

/// Answers from `entries`: those whose path holds the text, in the order asked; `left_out` more are said to follow. This
/// PC keeps none.
pub(crate) fn answers(entries: Vec<EntryInfoOwned>, left_out: u64) -> ReadEntries {
    Arc::new(move |_api, query, _after| {
        let text = query.text.as_ref().map_or("", |text| text.as_str());
        let mut found: Vec<EntryInfoOwned> = entries
            .iter()
            .filter(|entry| query.place == DataPlaceOwned::Project && entry.path.0.contains(text))
            .cloned()
            .collect();
        match query.sort {
            EntrySort::Newest => found.sort_by_key(|entry| std::cmp::Reverse(entry.changed)),
            EntrySort::Largest => found.sort_by_key(|entry| std::cmp::Reverse(entry.size)),
            _ => found.sort_by(|one, other| one.path.cmp(&other.path)),
        }
        let page = EntryPageOwned {
            entries: MaxLen::new(found).expect("a page"),
            left_out: Count::new(left_out),
            next: None,
            old: OldItems::default(),
        };
        Box::pin(async move { Ok(page) })
    })
}
