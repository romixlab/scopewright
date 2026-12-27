//! One entry in full: what is said of it and what its columns hold.

use crate::Entries;
use crate::held::{Ranges, grid_facts};
use crate::index::described;
use crate::page::{Found, Runs, info, short};
use eventfull_core::RunId;
use eventfull_dataset::stored::{DatasetOwned, StoredConditionOwned, StoredConditionValueOwned, StoredLimitOwned};
use eventfull_dataset::{
    Axis, Column, ColumnFacts, ColumnIndex, ColumnKind, DatasetError, GridSource as _, OpenDataset, Parts, PlaceIndex, Places, Role,
    StoredCells, StoredRows, TableSource as _,
};
use eventfull_store::Store;
use std::sync::Arc;
use sw_api_types::{SessionTime, TimeRange};
use sw_data_api::{
    AxisInfoOwned, COLUMNS_PAGE_MAX, CellKindOwned, ColumnInfoOwned, ColumnNameOwned, ColumnRoleOwned, ConditionOwned, ConditionSaysOwned,
    DATA_REPLY_MAX, DataError, EntryDetailOwned, EntryInfoOwned, EntryStateOwned, LimitOwned, NewColumnOwned, OriginOwned, PathError,
};
use sw_items::ITEMS_CRATE;
use sw_items::derived_table::{DERIVED_TABLE_PATH, DerivedTableOwned};
use sw_items::recipe::RECIPE_RESULT_PATH;
use sw_items::table_source::{TABLE_SOURCE_PATH, TableSourceOwned};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// Most bytes of a column as JSON, without its texts.
const COLUMN_JSON_MAX: usize = 256;
/// What a reply keeps for all but the columns: the note, the conditions, the axes and the limits.
const REST_JSON_MAX: usize = DATA_REPLY_MAX / 2;

/// The start of `list` that fits. A store takes no more than fits, so nothing is lost of one written here.
fn few<T, const MAX: usize>(list: impl Iterator<Item = T>) -> MaxLen<Vec<T>, MAX> {
    MaxLen::new(list.take(MAX).collect()).expect("taken up to MAX")
}

/// What is told of an entry that is no table and no grid, such as a script.
pub fn bare(info: EntryInfoOwned) -> EntryDetailOwned {
    EntryDetailOwned {
        info,
        origin: OriginOwned::Written,
        sources: MaxLen::default(),
        stale: None,
        note: MaxLen::default(),
        conditions: MaxLen::default(),
        columns: MaxLen::default(),
        left_out: Count::new(0),
        next: None,
        axes: MaxLen::default(),
        limits: MaxLen::default(),
        outside: Count::new(0),
    }
}

/// The entry at `path`, its columns from the one at `from` on.
pub(crate) fn describe(
    entries: &Entries,
    store: &Arc<Store>,
    path: &str,
    from: Option<Index<Item, u32>>,
) -> Result<EntryDetailOwned, DataError> {
    let nothing = DataError::Path { why: PathError::NothingThere };
    let value = store.path_value(path).ok_or(nothing)?;
    let (path, known) = entries.with(store, |held| held.index.get(path)).ok_or(nothing)?;
    let mut runs = None;
    let sources = entries.facts(store, &path, &known).sources;
    let mut detail = bare(info(entries, store, Found::Kept(Arc::clone(&path), Arc::clone(&known)), &mut runs));
    let why = known
        .run
        .and_then(|run| sw_recipes::stale(store, &path).or_else(|| sw_data::stale::stale(store, run)));
    detail.stale = why.map(|why| short(&why)).or_else(|| {
        detail.info.is_stale.then(|| {
            let runs = runs.get_or_insert_with(|| Runs::of(entries, store));
            let gone = sources.iter().filter(|source| runs.is_replaced(**source)).count();
            short(&format!("{gone} of the {} entries it was made from changed since", sources.len()))
        })
    });
    detail.sources = few(sources.iter().copied());
    if let Some(run) = known.run {
        detail.origin = origin(store, run);
    }
    let Ok(said) = described(&value) else { return Ok(detail) };
    let (note, conditions, limits) = match &said {
        DatasetOwned::Table(table) => (&table.note, &table.conditions, &table.limits[..]),
        DatasetOwned::Grid(grid) => (&grid.note, &grid.conditions, &[][..]),
        DatasetOwned::Unknown(_) => return Ok(detail),
    };
    detail.note = short(note);
    detail.conditions = few(conditions.iter().filter_map(condition));
    detail.limits = few(limits.iter().map(limit));
    if let Err(error) = add_held(entries, store, &path, from, limits, &mut detail) {
        detail.info.state = EntryStateOwned::Damaged { why: short(&error.to_string()) };
    }
    Ok(detail)
}

/// How the entry of `run` came to be, as far as the run's record says.
fn origin(store: &Store, run: RunId) -> OriginOwned {
    let item = store.run_record(run).ok().and_then(|record| record.application);
    let Some(item) = item.filter(|item| item.ty.krate.crate_id == ITEMS_CRATE) else {
        return OriginOwned::Written;
    };
    match item.ty.path.as_str() {
        RECIPE_RESULT_PATH => OriginOwned::Recipe,
        DERIVED_TABLE_PATH => DerivedTableOwned::from_ww_bytes_owned(&item.value).map_or(OriginOwned::Written, |made| {
            let at = SessionTime::new;
            OriginOwned::Derived { range: TimeRange { start: at(made.start), end: at(made.end) } }
        }),
        TABLE_SOURCE_PATH => TableSourceOwned::from_ww_bytes_owned(&item.value)
            .map_or(OriginOwned::Written, |TableSourceOwned { file }| OriginOwned::Imported { file }),
        _ => OriginOwned::Written,
    }
}

/// Adds what the run of the entry at `path` says: its columns with what they hold, or its axes.
fn add_held(
    entries: &Entries,
    store: &Arc<Store>,
    path: &str,
    from: Option<Index<Item, u32>>,
    limits: &[StoredLimitOwned],
    detail: &mut EntryDetailOwned,
) -> Result<(), DatasetError> {
    match eventfull_dataset::open(store, path)? {
        OpenDataset::Table(rows) => {
            let ranges = Ranges::new(entries, store, &rows);
            add_columns(&rows, &ranges, from.map_or(0, |from| from.get()), detail)?;
            detail.outside = Count::new(ranges.outside(limits)?.get());
        }
        OpenDataset::Grid(quantities) => {
            detail.axes = few(quantities.first().map_or(&[][..], |first| first.axes()).iter().map(axis));
            let columns: Result<Vec<_>, _> = quantities.iter().map(quantity).collect();
            detail.columns = few(columns?.into_iter());
        }
    }
    Ok(())
}

/// Adds the columns of `rows` from the one at `from` on, as many as a reply has room for.
fn add_columns(rows: &StoredRows, ranges: &Ranges<'_>, from: u32, detail: &mut EntryDetailOwned) -> Result<(), DatasetError> {
    let all = rows.columns();
    let mut told: Vec<ColumnInfoOwned> = Vec::new();
    let mut takes = REST_JSON_MAX;
    for (at, column) in (0_u32..).zip(all.iter()).skip(from as usize) {
        takes = takes.saturating_add(json_max(column));
        if told.len() == COLUMNS_PAGE_MAX || (takes > DATA_REPLY_MAX && !told.is_empty()) {
            detail.next = Some(Index::new(at));
            detail.left_out = Count::new(u32::try_from(all.len()).unwrap_or(u32::MAX).saturating_sub(at));
            break;
        }
        told.push(info_of(column, ranges.of(ColumnIndex::new(at))?));
    }
    detail.columns = few(told.into_iter());
    Ok(())
}

fn info_of(column: &Column, facts: ColumnFacts) -> ColumnInfoOwned {
    ColumnInfoOwned {
        column: NewColumnOwned {
            name: ColumnNameOwned(short(&column.name)),
            unit: short(column.unit.symbol()),
            kind: match &column.kind {
                ColumnKind::Number { .. } => CellKindOwned::Number,
                ColumnKind::Date => CellKindOwned::Date,
                ColumnKind::Time(_) => CellKindOwned::Time,
                ColumnKind::Text => CellKindOwned::Text,
                ColumnKind::Choice(choices) => CellKindOwned::Choice(few(choices.iter().map(|choice| short(choice)))),
            },
            role: match &column.role {
                Role::Independent => ColumnRoleOwned::Independent,
                Role::Measured => ColumnRoleOwned::Measured,
                Role::ErrorOf(of) => ColumnRoleOwned::ErrorOf(ColumnNameOwned(short(of))),
                Role::Label => ColumnRoleOwned::Label,
            },
        },
        missing: Count::new(facts.missing.get()),
        least: facts.least,
        most: facts.most,
    }
}

/// Most bytes `column` takes as JSON.
fn json_max(column: &Column) -> usize {
    let choices = match &column.kind {
        ColumnKind::Choice(choices) => choices.iter().map(|choice| choice.len().saturating_add(2)).sum(),
        _ => 0_usize,
    };
    let of = match &column.role {
        Role::ErrorOf(of) => of.len(),
        _ => 0,
    };
    let texts = [column.name.len(), column.unit.symbol().len(), of, choices]
        .into_iter()
        .fold(0, usize::saturating_add);
    texts.saturating_mul(2).saturating_add(COLUMN_JSON_MAX)
}

/// What the cells of a grid say, as a column. The parts of a complex number have no range in common, so it tells none.
fn quantity(cells: &StoredCells) -> Result<ColumnInfoOwned, DatasetError> {
    let facts = match cells.parts() {
        Parts::One => grid_facts(cells)?,
        Parts::Complex => ColumnFacts::default(),
    };
    let said = cells.quantity();
    Ok(info_of(&Column::number(&said.name, said.unit.symbol()), facts))
}

fn axis(axis: &Axis) -> AxisInfoOwned {
    let place = |at| axis.at(PlaceIndex::new(at)).unwrap_or(f64::NAN);
    AxisInfoOwned {
        name: short(axis.name()),
        unit: short(axis.unit().symbol()),
        count: Count::new(axis.count()),
        first: place(0),
        last: place(axis.count().saturating_sub(1)),
        is_regular: matches!(axis.places(), Places::Regular { .. }),
    }
}

/// A condition as a reply tells it; `None` for one of a later version.
fn condition(stored: &StoredConditionOwned) -> Option<ConditionOwned> {
    let says = match &stored.value {
        StoredConditionValueOwned::Number(number) => ConditionSaysOwned::Number { value: number.value, unit: short(&number.unit) },
        StoredConditionValueOwned::Text(text) => ConditionSaysOwned::Text(short(text)),
        StoredConditionValueOwned::Unknown(_) => return None,
    };
    Some(ConditionOwned { name: short(&stored.name), says })
}

fn limit(stored: &StoredLimitOwned) -> LimitOwned {
    LimitOwned {
        column: ColumnNameOwned(short(&stored.column)),
        lower: stored.lower,
        upper: stored.upper,
    }
}
