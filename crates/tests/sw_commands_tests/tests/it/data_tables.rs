//! Tables and grids of a project made, filled and read by the commands of the area `data` (DATA-4).

use crate::{AGENT, Bench};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{
    AxisPlacesOwned, AxisSpan, BoxQueryOwned, CellKindOwned, ColumnNameOwned, ColumnRoleOwned, Data as _, DataCellOwned, DataError,
    DiskError, EntryInfoOwned, EntryKindOwned, EntryQueryOwned, EntrySort, EntryStateOwned, NewAxisOwned, NewCellsOwned, NewColumnOwned,
    NewDatasetOwned, NewRowOwned, NewShapeOwned, PathError, QuantityOwned, RowPick, RowQueryOwned, TableError,
};
use sw_session_api::{History as _, Project as _, Session as _};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index};

const PATH: &str = "data/bench/gain";

fn len<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short enough")
}

fn few<T, const MAX: usize>(list: Vec<T>) -> MaxLen<Vec<T>, MAX> {
    MaxLen::new(list).expect("few")
}

/// The path of the table that [fill] makes.
pub(crate) fn path() -> DataPathOwned {
    DataPathOwned(len(PATH))
}

fn at() -> DataRefOwned {
    DataRefOwned { place: DataPlaceOwned::Project, path: path() }
}

fn new(shape: NewShapeOwned, replace: bool) -> NewDatasetOwned {
    NewDatasetOwned {
        path: path(),
        shape,
        conditions: MaxLen::default(),
        note: len(""),
        replace,
    }
}

/// A table with one column of numbers.
fn gain(replace: bool) -> NewDatasetOwned {
    let column = NewColumnOwned {
        name: ColumnNameOwned(len("gain")),
        unit: len("dB"),
        kind: CellKindOwned::Number,
        role: ColumnRoleOwned::Measured,
    };
    new(NewShapeOwned::Table { columns: few(vec![column]) }, replace)
}

/// A row for each of `values`; NaN for a cell without a value.
fn cells(values: &[f64]) -> NewCellsOwned {
    let cell = |v: f64| {
        if v.is_nan() {
            DataCellOwned::Missing
        } else {
            DataCellOwned::Number(v)
        }
    };
    let row = |v: &f64| NewRowOwned { cells: few(vec![cell(*v)]) };
    NewCellsOwned::Rows(few(values.iter().map(row).collect()))
}

/// Makes the table whole with `values`, as the caller of `cx`.
pub(crate) async fn fill(bench: &Bench, cx: &CallContext, replace: bool, values: &[f64]) -> Result<(), CallError<DataError>> {
    let data = bench.served.data();
    data.create(cx, gain(replace)).await?;
    data.append(cx, path(), Some(Index::new(0)), cells(values)).await?;
    data.finish(cx, path()).await
}

/// The numbers the table holds, and whether it grows still.
async fn read(bench: &Bench, cx: &CallContext) -> Result<(Vec<f64>, bool), CallError<DataError>> {
    let query = RowQueryOwned {
        at: at(),
        columns: MaxLen::default(),
        from: Index::new(0),
        to: None,
        pick: RowPick::Every,
    };
    let page = bench.served.data().rows(cx, query).await?;
    let number = |cell: &DataCellOwned| match cell {
        DataCellOwned::Number(v) => *v,
        other => panic!("a number: {other:?}"),
    };
    Ok((page.rows.iter().map(|row| number(&row.cells[0])).collect(), page.is_growing))
}

fn api_error<T: core::fmt::Debug>(answer: Result<T, CallError<DataError>>) -> DataError {
    match answer.expect_err("refused") {
        CallError::Api(error) => error,
        other => panic!("an error of the area: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_makes_a_table_that_everyone_reads_while_it_grows() {
    let bench = Bench::on_files();
    let (data, agent) = (bench.served.data(), Bench::agent());
    data.create(&agent, gain(false)).await.expect("made");
    let added = data.append(&agent, path(), Some(Index::new(0)), cells(&[1.0, 2.0])).await.expect("added");
    assert_eq!(added.now.get(), 2);
    assert_eq!(read(&bench, &Bench::person()).await.expect("readable"), (vec![1.0, 2.0], true));

    let others = data.append(&Bench::person(), path(), None, cells(&[3.0])).await;
    assert!(matches!(api_error(others), DataError::Table { why: TableError::OtherWriter { .. } }));
    data.finish(&agent, path()).await.expect("finished");
    assert_eq!(read(&bench, &agent).await.expect("readable"), (vec![1.0, 2.0], false));
}

#[tokio::test(start_paused = true)]
async fn no_path_is_replaced_by_a_call_that_does_not_say_so() {
    let bench = Bench::on_files();
    fill(&bench, &Bench::person(), false, &[1.0]).await.expect("whole");
    for cx in [Bench::agent(), Bench::person()] {
        let again = bench.served.data().create(&cx, gain(false)).await;
        assert_eq!(api_error(again), DataError::Path { why: PathError::Taken });
        assert_eq!(read(&bench, &cx).await.expect("readable"), (vec![1.0], false));
    }
    fill(&bench, &Bench::agent(), true, &[5.0]).await.expect("replaced");
    assert_eq!(read(&bench, &Bench::person()).await.expect("readable"), (vec![5.0], false));
}

#[tokio::test(start_paused = true)]
async fn a_table_ends_early_with_the_caller_that_filled_it() {
    let bench = Bench::on_files();
    let data = bench.served.data();
    data.create(&Bench::agent(), gain(false)).await.expect("made");
    data.append(&Bench::agent(), path(), None, cells(&[1.0])).await.expect("added");
    bench.commands.actors().leave(AGENT);
    let person = Bench::person();
    // it is closed on a thread of its own
    while read(&bench, &person).await.expect("readable").1 {
        tokio::task::yield_now().await;
    }
    assert_eq!(read(&bench, &person).await.expect("readable").0, [1.0]);
    let more = data.append(&person, path(), None, cells(&[2.0])).await;
    assert!(matches!(api_error(more), DataError::Table { .. }));
}

#[tokio::test(start_paused = true)]
async fn a_table_made_is_an_unsaved_change() {
    let bench = Bench::on_files();
    let person = Bench::person();
    let session = bench.served.session();
    assert!(!session.current(&person).await.expect("the one session").unsaved);
    fill(&bench, &person, false, &[1.0]).await.expect("whole");
    assert!(session.current(&person).await.expect("the one session").unsaved);
}

#[tokio::test(start_paused = true)]
async fn a_table_made_with_its_rows_is_whole_at_once() {
    let bench = Bench::on_files();
    let (data, agent) = (bench.served.data(), Bench::agent());
    data.create_whole(&agent, gain(false), cells(&[1.0, 2.0])).await.expect("made");
    assert_eq!(read(&bench, &Bench::person()).await.expect("readable"), (vec![1.0, 2.0], false));
    let more = data.append(&agent, path(), None, cells(&[3.0])).await;
    assert!(matches!(api_error(more), DataError::Table { why: TableError::Finished }));
    assert!(bench.served.session().current(&agent).await.expect("the one session").unsaved);
}

#[tokio::test(start_paused = true)]
async fn rows_refused_leave_nothing_new_and_what_lay_there_stays() {
    let bench = Bench::on_files();
    let (data, person) = (bench.served.data(), Bench::person());
    // two cells in a table of one column
    let row = NewRowOwned {
        cells: few(vec![DataCellOwned::Number(1.0), DataCellOwned::Number(2.0)]),
    };
    let wrong = NewCellsOwned::Rows(few(vec![row]));
    let made = data.create_whole(&person, gain(false), wrong.clone()).await;
    assert!(matches!(api_error(made), DataError::Table { why: TableError::Cell { .. } }));
    assert!(entries(&bench).await.is_empty(), "nothing is made");
    data.create_whole(&person, gain(false), cells(&[5.0])).await.expect("the path is free");
    let again = data.create_whole(&person, gain(true), wrong).await;
    assert!(matches!(api_error(again), DataError::Table { why: TableError::Cell { .. } }));
    assert_eq!(read(&bench, &person).await.expect("readable"), (vec![5.0], false));
}

/// The entries of the project, by path.
async fn entries(bench: &Bench) -> Vec<EntryInfoOwned> {
    let query = EntryQueryOwned {
        place: DataPlaceOwned::Project,
        under: None,
        kind: None,
        text: None,
        sort: EntrySort::Path,
    };
    bench.served.data().list(&Bench::person(), query, None).await.expect("listed").entries.into_inner()
}

/// The list names a table from its first row on, who made it, and forgets it with the undo.
#[tokio::test(start_paused = true)]
async fn the_list_follows_a_table_from_its_making_to_its_undo() {
    let bench = Bench::on_files();
    let (data, agent) = (bench.served.data(), Bench::agent());
    data.create(&agent, gain(false)).await.expect("made");
    data.append(&agent, path(), None, cells(&[1.0, 2.0])).await.expect("added");
    let listed = entries(&bench).await;
    assert_eq!((listed.len(), &listed[0].path, &listed[0].state), (1, &path(), &EntryStateOwned::Growing));
    assert!(matches!(listed[0].kind, EntryKindOwned::Table { rows, .. } if rows.get() == 2));
    assert_eq!(listed[0].by, bench.commands.actors().me(AGENT).expect("joined").id);
    assert!(listed[0].by_name.is_some());
    data.finish(&agent, path()).await.expect("finished");
    assert_eq!(entries(&bench).await[0].state, EntryStateOwned::Whole);
    for _ in 0..2 {
        bench.served.session().history().undo(&agent).await.expect("undone");
    }
    assert!(entries(&bench).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_grid_answers_boxes_once_it_is_whole() {
    let bench = Bench::on_files();
    let (data, cx) = (bench.served.data(), Bench::agent());
    let axis = |name: &str, count| NewAxisOwned {
        name: len(name),
        unit: len("V"),
        places: AxisPlacesOwned::Regular { first: 1.0, step: 0.5, count: Count::new(count) },
    };
    let quantity = QuantityOwned { name: len("efficiency"), unit: len("%") };
    let shape = NewShapeOwned::Grid { axes: few(vec![axis("input", 2), axis("load", 2)]), quantity };
    data.create(&cx, new(shape, false)).await.expect("made");
    let numbers = NewCellsOwned::Numbers(few(vec![Some(1.0), Some(2.0), None, Some(4.0)]));
    data.append(&cx, path(), None, numbers).await.expect("added");
    let of_input = |from| {
        let span = |from, to| AxisSpan {
            from: Index::new(from),
            to: Some(Index::new(to)),
            at_most: Count::new(2),
        };
        BoxQueryOwned { at: at(), spans: few(vec![span(from, from + 1), span(0, 2)]) }
    };
    assert_eq!(api_error(data.cells(&cx, of_input(1)).await), DataError::Path { why: PathError::NothingThere });
    data.finish(&cx, path()).await.expect("whole");
    assert_eq!(data.cells(&cx, of_input(1)).await.expect("a box").cells.to_vec(), [None, Some(4.0)]);
}

#[tokio::test(start_paused = true)]
async fn a_table_answers_no_box_and_this_pc_keeps_none_at_its_path() {
    let bench = Bench::on_files();
    let (data, cx) = (bench.served.data(), Bench::person());
    let ask = || BoxQueryOwned { at: at(), spans: MaxLen::default() };
    fill(&bench, &cx, false, &[1.0]).await.expect("whole");
    assert_eq!(api_error(data.cells(&cx, ask()).await), DataError::Table { why: TableError::OtherKind });
    let pc = DataRefOwned { place: DataPlaceOwned::Pc, path: path() };
    let elsewhere = data.cells(&cx, BoxQueryOwned { at: pc, spans: MaxLen::default() }).await;
    assert_eq!(api_error(elsewhere), DataError::Path { why: PathError::NothingThere });
}

#[tokio::test(start_paused = true)]
async fn a_project_in_a_file_is_saved_as_another_while_a_table_is_filled() {
    let bench = Bench::on_files();
    let person = Bench::person();
    let (data, session) = (bench.served.data(), bench.served.session());
    let project = session.project();
    let file = |name: &str| crate::project::at(&bench.root.path().join(name));
    project.save_as(&person, file("one.wwt")).await.expect("saved");
    project.close(&person).await.expect("nothing to save");
    session.open(&person, file("one.wwt")).await.expect("opened");
    // whatever the disk of this PC has left
    bench.commands.answer_disk_left(Count::new(u64::MAX));
    data.create(&person, gain(false)).await.expect("made");
    data.append(&person, path(), None, cells(&[1.0, 2.0])).await.expect("added");
    project.save_as(&person, file("two.wwt")).await.expect("saved under another name");
    assert_eq!(read(&bench, &person).await.expect("readable"), (vec![1.0, 2.0], false), "its rows came along");
    let more = data.append(&person, path(), None, cells(&[3.0])).await;
    assert_eq!(api_error(more), DataError::Table { why: TableError::Finished });
}

#[tokio::test(start_paused = true)]
async fn a_table_on_disk_takes_no_rows_past_the_room_to_keep() {
    let bench = Bench::on_files();
    let (data, person) = (bench.served.data(), Bench::person());
    data.create(&person, gain(false)).await.expect("made");
    bench.commands.answer_disk_left(Count::new(0));
    data.append(&person, path(), None, cells(&[1.0])).await.expect("memory takes no disk");
    let saved = crate::project::at(&bench.root.path().join("one.wwt"));
    bench.served.session().project().save_as(&person, saved).await.expect("saved");
    bench.commands.answer_disk_left(Count::new(0));
    let full = data.append(&person, path(), None, cells(&[2.0])).await;
    assert!(matches!(api_error(full), DataError::Disk { why: DiskError::NoRoom { .. } }));
}

/// The way back is one step of the caller's undo.
#[tokio::test(start_paused = true)]
async fn an_entry_is_described_and_goes_back_to_a_version_by_an_undoable_edit() {
    let bench = Bench::on_files();
    let (data, cx) = (bench.served.data(), Bench::agent());
    fill(&bench, &cx, false, &[1.0, 2.0]).await.expect("whole");
    fill(&bench, &cx, true, &[5.0]).await.expect("replaced");
    let most = async || data.describe(&cx, at(), None).await.expect("described").columns[0].most;
    assert_eq!(most().await, Some(5.0));
    let versions = data.versions(&cx, path(), None).await.expect("versions").versions;
    assert_eq!(versions.len(), 2, "each filling is one");
    data.go_back(&cx, path(), versions[1].version).await.expect("back");
    assert_eq!(most().await, Some(2.0));
    bench.served.session().history().undo(&cx).await.expect("undone");
    assert_eq!(most().await, Some(5.0));
    let nothing = DataPathOwned(len("scripts/none"));
    let script = data.describe(&cx, DataRefOwned { path: nothing, ..at() }, None).await;
    assert_eq!(api_error(script), DataError::Path { why: PathError::NothingThere });
}
