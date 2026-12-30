//! Tables made, added to and read: the commands' side over a real project, and the sink of an import.

use core::ops::ControlFlow;
use eventfull_core::{Actor, ActorId as StoreActor, ClockKey, ProducerOwned, RunRecordOwned};
use eventfull_dataset::{
    Axis, Column, Columns, Conditions, GridSource, HeldTable, MemoryGrid, MemoryTable, OpenDataset, StoredCells, StoredRows, TableSource,
    Values,
};
use eventfull_store::{MemoryBound, Store, StoreOptions};
use std::path::Path;
use std::sync::{Arc, LazyLock};
use sw_api_types::{ActorId, DataPathOwned, DataPlaceOwned, DataRefOwned, LimitError};
use sw_data::import::{SinkError, TableSink};
use sw_data::tables::{Maker, Place, StoreSink, StoredAt, TABLES_MAX, TABLES_OF_ONE_MAX, Tables, WriterId, free_path, open, write_table};
use sw_data::{boxes, rows};
use sw_data_api::{
    AxisPlacesOwned, AxisSpan, BoxQueryOwned, CellKindOwned, ColumnNameOwned, ColumnRoleOwned, DATA_REPLY_MAX, DataCellOwned, DataError,
    NewAxisOwned, NewCellsOwned, NewColumnOwned, NewDatasetOwned, NewRowOwned, NewShapeOwned, PathError, QuantityOwned, RowPageOwned,
    RowPick, RowQueryOwned, TableError,
};
use sw_import_csv::Report;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use ww_self::{ApiBundleOwned, TypeLocationOwned, TypeOwned, ValueOwned};
use ww_si::{Bytes, Count, Index};
use ww_version::{FullVersionOwned, VersionOwned};

const PATH: &str = "data/bench/sweep";
/// The clock of the session's timeline.
const SESSION: ClockKey = ClockKey(0x5e);
const ANNE: WriterId = WriterId { actor: ActorId(1), connection: 1 };
const BEN: WriterId = WriterId { actor: ActorId(2), connection: 2 };

fn store(root: &Path) -> Arc<Store> {
    Arc::new(Store::open(&root.join("p.wwt"), StoreOptions::deterministic()).expect("a project"))
}

fn maker() -> Maker {
    Maker {
        by: Actor { id: StoreActor(0), session: 0 },
        record: RunRecordOwned {
            producer: ProducerOwned {
                id: "test".into(),
                version: FullVersionOwned::new("sw_data".into(), VersionOwned::new(0, 1, 0)),
                git_sha: String::new(),
            },
            settings: None,
            inputs: Vec::new(),
            covers: None,
            covers_parts: Vec::new(),
            application: None,
            aliases: Vec::new(),
        },
    }
}

fn len<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short enough")
}

fn column(name: &str, kind: CellKindOwned) -> NewColumnOwned {
    NewColumnOwned {
        name: ColumnNameOwned(len(name)),
        unit: len(""),
        kind,
        role: ColumnRoleOwned::Measured,
    }
}

fn new(path: &str, shape: NewShapeOwned) -> NewDatasetOwned {
    NewDatasetOwned {
        path: DataPathOwned(len(path)),
        shape,
        conditions: MaxLen::default(),
        note: len(""),
        replace: false,
    }
}

fn table(path: &str, columns: Vec<NewColumnOwned>) -> NewDatasetOwned {
    new(path, NewShapeOwned::Table { columns: MaxLen::new(columns).expect("few") })
}

fn gain(path: &str) -> NewDatasetOwned {
    table(path, vec![column("gain", CellKindOwned::Number), column("remark", CellKindOwned::Text)])
}

fn row(cells: Vec<DataCellOwned>) -> NewRowOwned {
    NewRowOwned { cells: MaxLen::new(cells).expect("few") }
}

fn rows_of(rows: Vec<NewRowOwned>) -> NewCellsOwned {
    NewCellsOwned::Rows(MaxLen::new(rows).expect("few"))
}

/// Rows with these gains, each with a remark.
fn gains(values: &[f64]) -> NewCellsOwned {
    rows_of(
        values
            .iter()
            .map(|v| row(vec![DataCellOwned::Number(*v), DataCellOwned::Text(len("ok"))]))
            .collect(),
    )
}

fn query(from: u64, to: Option<u64>, pick: RowPick) -> RowQueryOwned {
    RowQueryOwned {
        at: DataRefOwned { place: DataPlaceOwned::Project, path: DataPathOwned(len(PATH)) },
        columns: MaxLen::default(),
        from: Index::new(from),
        to: to.map(Index::new),
        pick,
    }
}

/// How long `value` is as JSON, by its type `name` in the model of the commands.
fn json_len(value: &impl SerializeShrinkWrapOwned, name: &str) -> usize {
    static MODEL: LazyLock<ApiBundleOwned> = LazyLock::new(|| {
        let mut model = ApiBundleOwned::from_ww_bytes_owned(&sw_api::SCOPEWRIGHT_API_BUNDLE).expect("the model");
        ww_self::generics::prepare(&mut model).expect("its types");
        model
    });
    let is_named =
        |at: &TypeLocationOwned| matches!(at, TypeLocationOwned::InLine { ty: TypeOwned::Struct(s), .. } if s.ident.as_str() == name);
    let at = MODEL.types.iter().position(is_named).expect("the type");
    let ty = TypeOwned::OutOfLine { type_idx: u32::try_from(at).expect("few types").into() };
    let bytes = value.to_ww_bytes_owned().expect("its bytes");
    let read = ValueOwned::des_shrink_wrap_dyn(&bytes, &ty, &MODEL).expect("it reads");
    let json = ww_json::Codec::new(&MODEL).to_json(&read, &ty).expect("JSON");
    serde_json::to_string(&json).expect("a text").len()
}

fn page(table: &dyn TableSource, asked: &RowQueryOwned) -> Result<RowPageOwned, DataError> {
    let page = rows::page(table, asked, &|_, _| None)?;
    let json = json_len(&page, "RowPage");
    assert!(json <= DATA_REPLY_MAX, "{json} bytes");
    Ok(page)
}

fn places(page: &RowPageOwned) -> Vec<u64> {
    page.rows.iter().map(|row| row.row.get()).collect()
}

fn stored(store: &Store, path: &str) -> StoredRows {
    match open(store, path).expect("it opens") {
        OpenDataset::Table(rows) => *rows,
        OpenDataset::Grid(_) => panic!("a table"),
    }
}

fn grid(store: &Store, path: &str) -> StoredCells {
    match open(store, path).expect("it opens") {
        OpenDataset::Grid(mut quantities) => quantities.remove(0),
        OpenDataset::Table(_) => panic!("a grid"),
    }
}

fn table_error(why: TableError) -> DataError {
    DataError::Table { why }
}

const NOTHING_THERE: DataError = DataError::Path { why: PathError::NothingThere };

#[test]
fn a_table_is_made_filled_read_while_it_grows_and_finished() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    tables.create(ANNE, maker(), &gain(PATH), None).expect("made");
    assert_eq!(tables.append(ANNE, PATH, Some(Index::new(0)), &gains(&[1.0, 2.0])).expect("added").now.get(), 2);

    let rows = stored(&store, PATH);
    let first = page(&rows, &query(0, None, RowPick::Every)).expect("a page");
    assert_eq!((places(&first), first.is_growing), (vec![0, 1], true));
    let cells = vec![DataCellOwned::Number(2.0), DataCellOwned::Text(len("ok"))];
    assert_eq!(first.rows[1].cells.to_vec(), cells);

    // the same call again adds nothing, and says what is there
    let again = tables.append(ANNE, PATH, Some(Index::new(0)), &gains(&[1.0, 2.0]));
    assert_eq!(again, Err(table_error(TableError::NotNext { now: Index::new(2) })));
    assert_eq!(tables.append(ANNE, PATH, None, &gains(&[3.0])).expect("added").now.get(), 3);
    rows.refresh(&store).expect("read on");
    assert_eq!(places(&page(&rows, &query(2, None, RowPick::Every)).expect("a page")), [2]);

    tables.finish(ANNE, PATH).expect("whole");
    let rows = stored(&store, PATH);
    let last = page(&rows, &query(0, None, RowPick::Every)).expect("a page");
    assert_eq!((places(&last), last.is_growing, rows.ended_early()), (vec![0, 1, 2], false, false));
    assert_eq!(tables.append(ANNE, PATH, None, &gains(&[4.0])), Err(table_error(TableError::Finished)));
    assert_eq!(tables.finish(ANNE, PATH), Err(table_error(TableError::Finished)));
}

#[test]
fn only_the_writer_of_a_table_adds_to_it() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    tables.create(ANNE, maker(), &gain(PATH), None).expect("made");
    let other = table_error(TableError::OtherWriter { by: ANNE.actor });
    assert_eq!(tables.append(BEN, PATH, None, &gains(&[1.0])), Err(other));
    assert_eq!(tables.finish(BEN, PATH), Err(other));
    assert_eq!(tables.create(BEN, maker(), &NewDatasetOwned { replace: true, ..gain(PATH) }, None), Err(other));
    // another connection of the same actor is another writer
    let second = WriterId { connection: 9, ..ANNE };
    assert_eq!(tables.append(second, PATH, None, &gains(&[1.0])), Err(other));
    assert_eq!(tables.append(ANNE, PATH, None, &gains(&[1.0])).expect("added").now.get(), 1);
}

#[test]
fn a_writer_that_goes_leaves_its_rows_and_the_table_ended_early() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    tables.create(ANNE, maker(), &gain(PATH), None).expect("made");
    tables.create(BEN, maker(), &gain("data/other"), None).expect("made");
    tables.append(ANNE, PATH, None, &gains(&[1.0, 2.0])).expect("added");
    drop(tables.take_gone(|connection| connection != ANNE.connection));
    let rows = stored(&store, PATH);
    assert_eq!((rows.row_count().get(), rows.ended_early()), (2, true));
    assert_eq!(tables.append(ANNE, PATH, None, &gains(&[3.0])), Err(table_error(TableError::Finished)));
    assert_eq!(tables.append(BEN, "data/other", None, &gains(&[3.0])).expect("added").now.get(), 1);
}

#[test]
fn a_path_in_use_is_taken_only_with_replace() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    tables.create(ANNE, maker(), &gain(PATH), None).expect("made");
    tables.append(ANNE, PATH, None, &gains(&[1.0])).expect("added");
    let taken = Err(DataError::Path { why: PathError::Taken });
    assert_eq!(tables.create(ANNE, maker(), &gain(PATH), None), taken);
    tables.finish(ANNE, PATH).expect("whole");
    let before = store.path_value(PATH);
    assert_eq!(tables.create(BEN, maker(), &gain(PATH), None), taken);
    assert_eq!(store.path_value(PATH), before, "nothing changed");
    tables
        .create(BEN, maker(), &NewDatasetOwned { replace: true, ..gain(PATH) }, None)
        .expect("replaced");
    assert_eq!(stored(&store, PATH).row_count().get(), 0);
    assert_eq!(store.path_versions(PATH).len(), 3, "the one before is an older version");
}

#[test]
fn a_table_asked_for_wrongly_leaves_the_one_being_filled() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    tables.create(ANNE, maker(), &gain(PATH), None).expect("made");
    tables.append(ANNE, PATH, None, &gains(&[1.0])).expect("added");
    let twice = table(PATH, vec![column("a", CellKindOwned::Number), column("a", CellKindOwned::Number)]);
    tables
        .create(ANNE, maker(), &NewDatasetOwned { replace: true, ..twice }, None)
        .expect_err("a name twice");
    let added = tables.append(ANNE, PATH, None, &gains(&[2.0])).expect("it is filled on");
    assert_eq!(added.now.get(), 2);
}

#[test]
fn a_project_that_drops_its_oldest_takes_no_table_until_it_lies_on_disk() {
    let root = tempfile::tempdir().expect("scratch");
    let store = Store::memory(StoreOptions::deterministic(), MemoryBound::dropping(1 << 26)).expect("in memory");
    let store = Arc::new(store);
    let tables = Tables::new(&store, SESSION);
    let refused = Err(DataError::Path { why: PathError::Dropping });
    assert_eq!(tables.create(ANNE, maker(), &gain(PATH), None), refused);
    let copied = write_table(StoreSink::new(&store, place(PATH), maker()), &long(3), &mut |_| ControlFlow::Continue(()));
    assert!(matches!(copied, Err(SinkError::Failed(_))), "{copied:?}");
    assert_eq!(store.path_value(PATH), None);
    store.spill(&root.path().join("p.wwt")).expect("spilled");
    tables.create(ANNE, maker(), &gain(PATH), None).expect("a file keeps all");
}

#[test]
fn what_no_table_can_be_is_refused_at_its_place() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    let refused = |new: NewDatasetOwned| tables.create(ANNE, maker(), &new, None).expect_err("refused");
    assert_eq!(refused(gain("files/sweep")), DataError::Path { why: PathError::WrongRoot });
    assert_eq!(refused(gain("sweep")), DataError::Path { why: PathError::Malformed });
    let at = |column| table_error(TableError::Column { column: Index::new(column) });
    let number = |name| column(name, CellKindOwned::Number);
    assert_eq!(refused(table(PATH, vec![number("a"), number("a")])), at(1));
    assert_eq!(refused(table(PATH, vec![number("a"), number("")])), at(1));
    assert_eq!(refused(table(PATH, vec![number("a"), number("b\u{202e}")])), at(1));
    assert_eq!(refused(gain("data/a\u{202e}b")), DataError::Path { why: PathError::Malformed });
    let error_of = |of| NewColumnOwned {
        role: ColumnRoleOwned::ErrorOf(ColumnNameOwned(len(of))),
        ..number("b")
    };
    assert_eq!(refused(table(PATH, vec![number("a"), error_of("c")])), at(1));
    // no recording of the project has the session's clock yet
    assert_eq!(refused(table(PATH, vec![number("a"), column("moment", CellKindOwned::Time)])), at(1));
    assert_eq!(store.path_value(PATH), None);

    tables.create(ANNE, maker(), &table(PATH, vec![error_of("a"), number("a")]), None).expect("made");
    let cell = |row, cell| Err(table_error(TableError::Cell { row: Index::new(row), cell: Index::new(cell) }));
    let good = || row(vec![DataCellOwned::Number(1.0), DataCellOwned::Missing]);
    let text = row(vec![DataCellOwned::Number(1.0), DataCellOwned::Text(len("no"))]);
    let add = |rows| tables.append(ANNE, PATH, None, &rows_of(rows));
    assert_eq!(add(vec![good(), text]), cell(1, 1));
    assert_eq!(add(vec![good(), row(vec![DataCellOwned::Missing])]), cell(1, 1));
    assert_eq!(add(vec![row(vec![DataCellOwned::Number(f64::NAN), DataCellOwned::Missing])]), cell(0, 0));
    let numbers = NewCellsOwned::Numbers(MaxLen::new(vec![Some(1.0)]).expect("few"));
    assert_eq!(tables.append(ANNE, PATH, None, &numbers), Err(table_error(TableError::OtherKind)));
    assert_eq!(add(vec![good()]).expect("added").now.get(), 1, "none of the refused rows was added");
}

#[test]
fn a_choice_that_is_not_in_the_list_is_refused_at_its_cell() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    let verdict = CellKindOwned::Choice(MaxLen::new(vec![len("pass"), len("fail")]).expect("few"));
    tables.create(ANNE, maker(), &table(PATH, vec![column("verdict", verdict)]), None).expect("made");
    let said = |text| row(vec![DataCellOwned::Text(len(text))]);
    tables.append(ANNE, PATH, None, &rows_of(vec![said("fail")])).expect("added");
    let wrong = tables.append(ANNE, PATH, None, &rows_of(vec![said("pass"), said("perhaps")]));
    assert_eq!(wrong, Err(table_error(TableError::Cell { row: Index::new(1), cell: Index::new(0) })));
}

#[test]
fn only_so_many_tables_are_filled_at_once() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    let too_many = |max: usize| Err(DataError::Limit { limit: LimitError::TooMany { max: max as u32 } });
    let of = |n: usize| WriterId { connection: 1 + (n / TABLES_OF_ONE_MAX) as u64, ..ANNE };
    for n in 0..TABLES_MAX {
        if n == TABLES_OF_ONE_MAX {
            let more = tables.create(ANNE, maker(), &gain(PATH), None);
            assert_eq!(more, too_many(TABLES_OF_ONE_MAX), "one connection leaves places to others");
        }
        tables.create(of(n), maker(), &gain(&format!("data/{n}")), None).expect("made");
    }
    let more = tables.create(WriterId { connection: 99, ..ANNE }, maker(), &gain(PATH), None);
    assert_eq!(more, too_many(TABLES_MAX));
    tables.finish(ANNE, "data/0").expect("whole");
    tables.create(ANNE, maker(), &gain(PATH), None).expect("there is a place again");
}

fn map() -> NewDatasetOwned {
    let axis = |name: &str, count| NewAxisOwned {
        name: len(name),
        unit: len("V"),
        places: AxisPlacesOwned::Regular { first: 1.0, step: 0.5, count: Count::new(count) },
    };
    let axes = MaxLen::new(vec![axis("input", 2), axis("load", 3)]).expect("few");
    new(
        PATH,
        NewShapeOwned::Grid {
            axes,
            quantity: QuantityOwned { name: len("efficiency"), unit: len("%") },
        },
    )
}

#[test]
fn a_grid_is_filled_in_order_and_listed_once_it_is_finished() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    let cells = |cells: &[Option<f64>]| NewCellsOwned::Numbers(MaxLen::new(cells.to_vec()).expect("few"));
    tables.create(ANNE, maker(), &map(), None).expect("made");
    assert_eq!(
        tables
            .append(ANNE, PATH, None, &cells(&[Some(1.0), Some(2.0), None, Some(4.0)]))
            .expect("added")
            .now
            .get(),
        4
    );
    let short = Err(table_error(TableError::NotNext { now: Index::new(4) }));
    assert_eq!(tables.finish(ANNE, PATH), short);
    assert_eq!(open(&store, PATH).err(), Some(NOTHING_THERE), "half a grid is not listed");
    let long = tables.append(ANNE, PATH, None, &cells(&[Some(5.0); 3]));
    assert_eq!(long, Err(table_error(TableError::Cell { row: Index::new(0), cell: Index::new(2) })));
    tables.append(ANNE, PATH, Some(Index::new(4)), &cells(&[Some(5.0), Some(6.0)])).expect("added");
    tables.finish(ANNE, PATH).expect("whole");

    let all = boxes::answer(&grid(&store, PATH), &box_of(Vec::new())).expect("a box");
    assert_eq!(all.cells.to_vec(), [Some(1.0), Some(2.0), None, Some(4.0), Some(5.0), Some(6.0)]);
    assert_eq!(all.axes[1].places.to_vec(), [1.0, 1.5, 2.0]);
}

/// Cells are counted as they arrive, over all writers, and given back with the grid that held them.
#[test]
fn the_grids_of_a_project_hold_only_so_many_bytes() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let max = Bytes::new(48);
    let tables = Tables::new(&store, SESSION).with_grid_bytes_max(max);
    let numbers = |count: usize| NewCellsOwned::Numbers(MaxLen::new(vec![Some(1.0); count]).expect("few"));
    let other = "data/bench/other";
    tables.create(ANNE, maker(), &map(), None).expect("made");
    tables.create(BEN, maker(), &new(other, map().shape), None).expect("an empty grid holds nothing");
    tables.append(ANNE, PATH, None, &numbers(4)).expect("32 bytes");
    let full = |own| Err(table_error(TableError::GridsFull { max, own: Bytes::new(own), most_by: ANNE.actor }));
    assert_eq!(tables.append(BEN, other, None, &numbers(4)), full(0));
    tables.append(BEN, other, None, &numbers(2)).expect("16 bytes more fit");
    assert_eq!(tables.append(ANNE, PATH, None, &numbers(2)), full(32));
    drop(tables.take_gone(|connection| connection != BEN.connection));
    tables.append(ANNE, PATH, None, &numbers(2)).expect("what went gave its room back");
    tables.finish(ANNE, PATH).expect("whole");
    tables.create(ANNE, maker(), &new(other, map().shape), None).expect("made");
    tables.append(ANNE, other, None, &numbers(6)).expect("a finished grid holds nothing");
}

/// A grid whose tiles cut across its rows comes back cell by cell.
#[test]
fn a_grid_of_many_tiles_keeps_each_cell_at_its_place() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    let axis = |name: &str, count| NewAxisOwned {
        name: len(name),
        unit: len(""),
        places: AxisPlacesOwned::Regular { first: 0.0, step: 1.0, count: Count::new(count) },
    };
    let axes = MaxLen::new(vec![axis("a", 40), axis("b", 50), axis("c", 60)]).expect("few");
    let shape = NewShapeOwned::Grid { axes, quantity: QuantityOwned { name: len("n"), unit: len("") } };
    tables.create(ANNE, maker(), &new(PATH, shape), None).expect("made");
    let all: Vec<Option<f64>> = (0..120_000).map(|n| Some(f64::from(n))).collect();
    for part in all.chunks(8000) {
        tables
            .append(ANNE, PATH, None, &NewCellsOwned::Numbers(MaxLen::new(part.to_vec()).expect("a call")))
            .expect("added");
    }
    tables.finish(ANNE, PATH).expect("whole");
    let asked = box_of(vec![span(37, Some(38), 1), span(11, Some(13), 2), span(58, None, 9)]);
    let answer = boxes::answer(&grid(&store, PATH), &asked).expect("a box");
    let at = |a: u32, b: u32, c: u32| Some(f64::from((a * 50 + b) * 60 + c));
    assert_eq!(answer.cells.to_vec(), [at(37, 11, 58), at(37, 11, 59), at(37, 12, 58), at(37, 12, 59)]);
}

fn span(from: u32, to: Option<u32>, at_most: u32) -> AxisSpan {
    AxisSpan {
        from: Index::new(from),
        to: to.map(Index::new),
        at_most: Count::new(at_most),
    }
}

fn box_of(spans: Vec<AxisSpan>) -> BoxQueryOwned {
    BoxQueryOwned {
        at: DataRefOwned { place: DataPlaceOwned::Project, path: DataPathOwned(len(PATH)) },
        spans: MaxLen::new(spans).expect("few"),
    }
}

/// A grid of `counts` places whose cells count from 0.
fn counted(counts: &[u32]) -> MemoryGrid {
    let axis = |(at, count): (usize, &u32)| Axis::regular(&format!("axis {at}"), "", 0.0, 1.0, *count).expect("an axis");
    let axes: Vec<Axis> = counts.iter().enumerate().map(axis).collect();
    let quantity = eventfull_dataset::Quantity { name: "n".into(), unit: "".into() };
    let cells = (0..counts.iter().product::<u32>()).map(f64::from).collect();
    MemoryGrid::new(axes, quantity, Conditions::default(), cells).expect("a grid")
}

#[test]
fn a_cell_without_an_end_is_refused_and_the_mean_of_large_ones_is_told() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    let cells = |cells: &[f64]| NewCellsOwned::Numbers(MaxLen::new(cells.iter().copied().map(Some).collect()).expect("few"));
    tables.create(ANNE, maker(), &map(), None).expect("made");
    for wrong in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let at = Err(table_error(TableError::Cell { row: Index::new(0), cell: Index::new(1) }));
        assert_eq!(tables.append(ANNE, PATH, None, &cells(&[1.0, wrong])), at);
    }
    tables.append(ANNE, PATH, None, &cells(&[f64::MAX; 6])).expect("added");
    tables.finish(ANNE, PATH).expect("whole");
    let one = boxes::answer(&grid(&store, PATH), &box_of(vec![span(0, None, 1), span(0, None, 1)])).expect("a box");
    let mean = one.cells[0].expect("no cell is missing");
    assert!((mean / f64::MAX - 1.0).abs() < 1e-12, "{mean}");
}

#[test]
fn a_reduced_box_holds_the_mean_of_the_cells_each_place_stands_for() {
    let grid = counted(&[2, 5]);
    let answer = boxes::answer(&grid, &box_of(vec![span(0, None, 9), span(0, None, 3)])).expect("a box");
    // 0 1 | 2 3 | 4 and 5 6 | 7 8 | 9
    assert_eq!(answer.cells.to_vec(), [0.5, 2.5, 4.0, 5.5, 7.5, 9.0].map(Some));
    assert_eq!((answer.axes[1].places.to_vec(), answer.axes[1].reduced.get()), (vec![0.5, 2.5, 4.0], 2));
    assert_eq!((answer.left_out.get(), answer.next), (0, None));
}

#[test]
fn a_box_of_a_large_grid_fits_a_reply_and_goes_on_where_it_was_cut() {
    let grid = counted(&[900, 700]);
    let fits = |asked: BoxQueryOwned| {
        let answer = boxes::answer(&grid, &asked).expect("a box");
        let json = json_len(&answer, "CellBox");
        assert!(json <= DATA_REPLY_MAX, "{json} bytes");
        answer
    };
    let all = fits(box_of(Vec::new()));
    assert_eq!((all.left_out.get(), all.next), (0, None), "it is reduced, not cut");
    let (mut from, mut cells) = (0, Vec::new());
    loop {
        let answer = fits(box_of(vec![span(from, Some(20), 900), span(0, None, 700)]));
        cells.extend(answer.cells.to_vec());
        let Some(next) = answer.next else { break };
        assert!(answer.left_out.get() > 0);
        from = next.get();
    }
    assert_eq!(cells, (0..20 * 700).map(|n| Some(f64::from(n))).collect::<Vec<_>>());
}

#[test]
fn a_box_of_more_cells_than_one_call_reads_is_asked_for_in_parts() {
    let grid = counted(&[1 << 13, (1 << 11) + 1]);
    let whole = boxes::answer(&grid, &box_of(Vec::new()));
    assert_eq!(whole, Err(DataError::Limit { limit: LimitError::TooMany { max: boxes::CELLS_READ_MAX } }));
    let part = boxes::answer(&grid, &box_of(vec![span(0, Some(64), 4), span(0, None, 4)]));
    assert_eq!(part.expect("a part").cells.len(), 16);
}

#[test]
fn a_box_that_is_none_is_refused() {
    let grid = counted(&[4, 5]);
    let refused = |spans| boxes::answer(&grid, &box_of(spans)).expect_err("refused");
    assert_eq!(refused(vec![span(0, None, 1)]), table_error(TableError::Axis));
    assert_eq!(refused(vec![span(4, None, 1), span(0, None, 1)]), table_error(TableError::Empty));
    assert_eq!(refused(vec![span(0, None, 0), span(0, None, 1)]), table_error(TableError::Empty));
    assert_eq!(grid.axes().len(), 2);
}

fn long(rows: u32) -> HeldTable {
    let columns = Columns::new(vec![Column::number("n", ""), Column::label("remark")]).expect("columns");
    let numbers = (0..rows).map(|n| if n == 777 { 1e6 } else { f64::from(n % 10) }).collect();
    let texts = (0..rows).map(|n| Some(Arc::from(format!("row \"{n}\"").as_str()))).collect();
    HeldTable::new(columns, Conditions::default(), vec![Values::Numbers(numbers), Values::Texts(texts)]).expect("a table")
}

#[test]
fn pages_of_rows_follow_each_other_without_a_gap() {
    let table = long(3500);
    let (mut from, mut seen) = (0, Vec::new());
    loop {
        let page = page(&table, &query(from, None, RowPick::Every)).expect("a page");
        seen.extend(places(&page));
        assert_eq!(page.left_out.get(), 3500 - seen.len() as u64);
        let Some(next) = page.next else { break };
        from = next.get();
    }
    assert_eq!(seen, (0..3500).collect::<Vec<_>>());
}

#[test]
fn every_nth_row_and_the_peaks_of_a_long_table_come_in_a_page() {
    let table = long(5000);
    let nth = page(&table, &query(5, Some(4000), RowPick::Nth(Count::new(100)))).expect("a page");
    assert_eq!(places(&nth), (0..40).map(|n| 5 + n * 100).collect::<Vec<_>>());
    assert_eq!((nth.left_out.get(), nth.next), (4000 - 3906, None));
    let peaks = page(&table, &query(0, None, RowPick::Peaks(Count::new(4)))).expect("a page");
    assert!(places(&peaks).contains(&777), "the peak is there");
    assert!(peaks.rows.len() < 30);
}

#[test]
fn a_page_ends_early_rather_than_pass_a_reply() {
    let columns = Columns::new(vec![Column::label("text")]).expect("columns");
    let text: Arc<str> = Arc::from("\u{1}".repeat(3000).as_str());
    let table = HeldTable::new(columns, Conditions::default(), vec![Values::Texts(vec![Some(text); 20])]).expect("a table");
    let first = page(&table, &query(0, None, RowPick::Every)).expect("a page");
    assert_eq!((places(&first), first.next.map(Index::get), first.left_out.get()), (vec![0, 1, 2], Some(3), 17));

    let wide = (0..4000).map(|n| Column::number(&format!("a column with a long name {n}"), "")).collect();
    let cells = vec![Values::Numbers(vec![1.0]); 4000];
    let table = HeldTable::new(Columns::new(wide).expect("columns"), Conditions::default(), cells).expect("a table");
    let refused = page(&table, &query(0, None, RowPick::Every));
    assert_eq!(refused, Err(DataError::Limit { limit: LimitError::TooMany { max: 2000 } }));
}

#[test]
fn rows_of_long_texts_are_read_a_few_at_a_time() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let tables = Tables::new(&store, SESSION);
    let names: Vec<String> = (0..10).map(|n| format!("text {n}")).collect();
    let columns = names.iter().map(|name| column(name, CellKindOwned::Text)).collect();
    tables.create(ANNE, maker(), &table(PATH, columns), None).expect("made");
    let long = "x".repeat(4000);
    for _ in 0..100 {
        let rows = (0..10).map(|_| row(vec![DataCellOwned::Text(len(&long)); 10])).collect();
        tables.append(ANNE, PATH, None, &rows_of(rows)).expect("added");
    }
    tables.finish(ANNE, PATH).expect("whole");
    let answer = page(&stored(&store, PATH), &query(0, None, RowPick::Every)).expect("a page");
    assert!(!answer.rows.is_empty(), "a page has a row at least");
    assert_eq!(answer.next.map(Index::get), Some(answer.rows.len() as u64), "and says where it goes on");
}

#[test]
fn a_query_that_asks_for_nothing_is_refused() {
    let table = MemoryTable::sweep();
    let empty = Err(table_error(TableError::Empty));
    assert_eq!(page(&table, &query(5, Some(5), RowPick::Every)), empty);
    assert_eq!(page(&table, &query(0, None, RowPick::Nth(Count::new(0)))), empty);
    let unknown = RowQueryOwned {
        columns: MaxLen::new(vec![ColumnNameOwned(len("none"))]).expect("few"),
        ..query(0, None, RowPick::Every)
    };
    assert_eq!(page(&table, &unknown), Err(table_error(TableError::UnknownColumn)));
    let past = page(&table, &query(1 << 40, None, RowPick::Every)).expect("a page");
    assert_eq!((past.rows.len(), past.next, past.left_out.get()), (0, None, 0));
}

fn place(path: &str) -> Place {
    Place {
        path: path.into(),
        conditions: Conditions::default(),
        note: "from a file".into(),
        replace: false,
    }
}

fn numbers(cells: &[f64]) -> Vec<Values> {
    vec![Values::Numbers(cells.to_vec())]
}

fn begun(store: &Arc<Store>, path: &str) -> StoreSink {
    let mut sink = StoreSink::new(store, place(path), maker());
    sink.begin(&Columns::new(vec![Column::number("gain", "dB")]).expect("columns")).expect("begun");
    sink
}

#[test]
fn the_tables_of_one_file_are_listed_together_and_undone_together() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let mut sinks = vec![begun(&store, "data/a"), begun(&store, "data/b")];
    for sink in &mut sinks {
        sink.append(numbers(&[1.0, 2.0])).expect("rows");
        assert_eq!(store.path_value("data/a"), None, "not listed before it is whole");
        sink.whole(&Report::default()).expect("whole");
    }
    StoreSink::list(&mut sinks).expect("listed");
    let kept: Vec<StoredAt> = sinks.into_iter().map(TableSink::kept).collect();
    assert_eq!(kept.iter().map(|at| at.path.as_str()).collect::<Vec<_>>(), ["data/a", "data/b"]);
    let rows = stored(&store, "data/b");
    assert_eq!((rows.row_count().get(), rows.ended_early()), (2, false));
    assert_eq!(rows.description().run, kept[1].run);
    store.undo().expect("one step");
    assert_eq!((store.path_value("data/a"), store.path_value("data/b")), (None, None));
}

#[test]
fn a_free_path_has_a_name_that_every_system_takes_and_that_nothing_uses() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let free = |name: &str| free_path(&store, name).expect("a free one").0.to_string();
    assert_eq!(free("ice.wav samples"), "data/ice.wav samples");
    assert_eq!(free("  bus/1: rx\\tx\u{202e}\n "), "data/bus 1 rx tx");
    for name in ["", "..", "CON", "\u{7}"] {
        assert_eq!(free(name), "data/table", "{name:?}");
    }
    let long = free(&"\u{b5}".repeat(400));
    assert!(long.len() < 200, "{long}");

    for (taken, next) in [("data/table", "data/table 2"), ("data/table 2", "data/table 3")] {
        let mut sink = begun(&store, taken);
        sink.whole(&Report::default()).expect("whole");
        StoreSink::list(core::slice::from_mut(&mut sink)).expect("listed");
        assert_eq!(free("table"), next);
    }
}

#[test]
fn an_import_that_stops_lists_nothing_and_hides_its_run() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let mut stopped = begun(&store, "data/a");
    stopped.append(numbers(&[1.0])).expect("rows");
    drop(stopped);
    let mut whole = begun(&store, "data/b");
    whole.whole(&Report::default()).expect("whole");
    drop(whole);
    assert_eq!((store.path_value("data/a"), store.path_value("data/b")), (None, None));
    let state = store.project().state();
    assert_eq!(state.runs.len(), 2);
    assert!(state.runs.values().all(|run| run.hidden), "compacting frees them");
}

#[test]
fn a_table_that_cannot_be_listed_keeps_the_others_off_the_list() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let mut sinks = vec![begun(&store, "data/a"), begun(&store, "data/b")];
    sinks.iter_mut().for_each(|sink| sink.whole(&Report::default()).expect("whole"));
    // meanwhile somebody else puts a table there
    let tables = Tables::new(&store, SESSION);
    tables.create(ANNE, maker(), &gain("data/b"), None).expect("made");
    assert!(matches!(StoreSink::list(&mut sinks), Err(SinkError::Refused(_))));
    assert_eq!(store.path_value("data/a"), None);
    assert!(
        StoreSink::new(&store, place("data/b"), maker())
            .begin(&Columns::new(vec![Column::number("a", "")]).expect("one"))
            .is_err()
    );
}

#[test]
fn a_table_that_is_there_is_copied_and_the_room_is_kept() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let source = long(9000);
    let mut told = Vec::new();
    let copied = write_table(StoreSink::new(&store, place(PATH), maker()), &source, &mut |rows| {
        told.push(rows.get());
        ControlFlow::Continue(())
    });
    let at = copied.expect("written").expect("not stopped");
    assert_eq!((at.path.as_str(), told.last()), (PATH, Some(&9000)));
    let rows = stored(&store, PATH);
    let all = rows.columns().places();
    assert_eq!(rows.rows(&all, rows.all_rows()), source.rows(&all, source.all_rows()));

    let stopped = write_table(StoreSink::new(&store, place("data/b"), maker()), &source, &mut |_| ControlFlow::Break(()));
    assert_eq!(stopped.expect("no error"), None);
    let tight = StoreSink::new(&store, place("data/b"), maker()).with_room(|| Ok(Some(Bytes::new(100))));
    let full = write_table(tight, &source, &mut |_| ControlFlow::Continue(()));
    assert!(matches!(full, Err(SinkError::Full { .. })), "{full:?}");
    assert_eq!(store.path_value("data/b"), None);
}
