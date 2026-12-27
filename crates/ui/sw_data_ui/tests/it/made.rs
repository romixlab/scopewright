//! Made answers of `data.list`, `data.describe` and `data.versions`: a project with an entry of each group, held to the query as the session is.

use eventfull_core::ProjectRef;
use std::sync::Arc;
use sw_api::sw_api_types::{ActorId, DataPathOwned, DataPlaceOwned, EntryRef, ProjectId, TimeRange};
use sw_api::sw_data_api::{
    CellKindOwned, ColumnInfoOwned, ColumnNameOwned, ColumnRoleOwned, ConditionOwned, ConditionSaysOwned, EntryDetailOwned, EntryInfoOwned,
    EntryKindOwned, EntryPageOwned, EntrySort, EntryStateOwned, LimitOwned, NewColumnOwned, OldItems, OriginOwned, VersionInfoOwned,
    VersionWhatOwned, WallTime,
};
use sw_api::sw_script_api::{ScriptId, ScriptRevision, ScriptUse};
use sw_data_ui::{Detail, ReadDetail, ReadEntries};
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
        is_from_outside: None,
        by: ActorId(1),
        by_name: Some(MaxLen::new("roman".to_owned()).expect("short")),
        changed: WallTime::new(Nanos::new(i64::try_from(size).expect("small"))),
    }
}

pub(crate) fn table(rows: u64) -> EntryKindOwned {
    EntryKindOwned::Table { rows: Count::new(rows), columns: Count::new(3) }
}

pub(crate) fn file(media_type: &str) -> EntryKindOwned {
    EntryKindOwned::File { media_type: MaxLen::new(media_type.to_owned()).expect("short") }
}

/// An entry of each group, and one with each mark.
pub(crate) fn entries() -> Vec<EntryInfoOwned> {
    let script = EntryKindOwned::Script {
        script: SCRIPT,
        used_as: ScriptUse::Program,
        revision: ScriptRevision(1),
        is_old: false,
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
            is_from_outside: Some(true),
            by_name: None,
            ..entry("files/photos/setup.jpg", file("image/jpeg"), 2_100_000)
        },
        entry("files/limits.pdf", file("application/pdf"), 310_000),
        entry("files/first run.md", file("text/markdown"), 600),
        entry("scripts/burn-in", script, 1_200),
        entry("settings/timeline.fold_lanes", EntryKindOwned::Setting, 4),
    ]
}

/// [answers] of a project that keeps `old` in the way of an older version.
pub(crate) fn answers_with(entries: Vec<EntryInfoOwned>, old: OldItems) -> ReadEntries {
    let answers = answers(entries, 0);
    Arc::new(move |api, query, after| {
        let page = answers(api, query, after);
        Box::pin(async move { Ok(EntryPageOwned { old, ..page.await? }) })
    })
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

fn len<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn column(name: &str, unit: &str, role: ColumnRoleOwned, ends: (f64, f64)) -> ColumnInfoOwned {
    ColumnInfoOwned {
        column: NewColumnOwned {
            name: ColumnNameOwned(len(name)),
            unit: len(unit),
            kind: CellKindOwned::Number,
            role,
        },
        missing: Count::new(3),
        least: Some(ends.0),
        most: Some(ends.1),
    }
}

fn version(number: u64, what: VersionWhatOwned, day: i64) -> VersionInfoOwned {
    const DAY: i64 = 86_400_000_000_000;
    VersionInfoOwned {
        version: EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: number }),
        what,
        by: ActorId(1),
        by_name: Some(len("roman")),
        at: WallTime::new(Nanos::new((20_440 + day) * DAY)),
        size: Bytes::new(9_000),
    }
}

/// The entry of any table in full: imported, measured on a board, with a limit that rows lie outside of.
pub(crate) fn details() -> ReadDetail {
    Arc::new(move |_api, asked| {
        let limit = LimitOwned {
            column: ColumnNameOwned(len("efficiency")),
            lower: Some(80.0),
            upper: None,
        };
        let condition = |name: &str, says| ConditionOwned { name: len(name), says };
        let conditions = vec![
            condition("temperature", ConditionSaysOwned::Number { value: 85.0, unit: len("\u{b0}C") }),
            condition("board", ConditionSaysOwned::Text(len("B3"))),
        ];
        let entry = EntryDetailOwned {
            info: entry(&asked.path.0, table(401), 9_000),
            origin: OriginOwned::Imported { file: len("sweep.csv") },
            sources: MaxLen::default(),
            stale: Some(len("1 of the 1 entries it was made from changed since")),
            note: len("Second run, after the fan was fixed."),
            conditions: MaxLen::new(conditions).expect("few"),
            columns: MaxLen::default(),
            left_out: Count::new(0),
            next: None,
            axes: MaxLen::default(),
            limits: MaxLen::new(vec![limit]).expect("few"),
            outside: Count::new(12),
        };
        let columns = vec![
            column("load current", "A", ColumnRoleOwned::Independent, (0.01, 12.0)),
            column("efficiency", "%", ColumnRoleOwned::Measured, (41.25, 93.2)),
        ];
        let versions = vec![version(3, VersionWhatOwned::Described, 2), version(2, VersionWhatOwned::Put, 1)];
        Box::pin(async move { Ok(Detail { entry, columns, versions, versions_left: Count::new(0) }) })
    })
}

/// [details] of a table made from `range` of a track.
pub(crate) fn derived(range: TimeRange) -> ReadDetail {
    let details = details();
    Arc::new(move |api, asked| {
        let read = details(api, asked);
        Box::pin(async move {
            let mut detail = read.await?;
            detail.entry.origin = OriginOwned::Derived { range };
            Ok(detail)
        })
    })
}
