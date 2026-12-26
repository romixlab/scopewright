//! Copies from a project to this PC, and from there into another project.

use crate::made::{Bench, GAIN, has_gains, maker, on_pc, put_file, put_table, room};
use core::ops::ControlFlow;
use eventfull_core::{PathContentOwned, PathEditOwned, PathValueOwned, PutPathOwned, TypedItemOwned};
use eventfull_dataset::{Axis, CellBox, GridSource as _, NewGrid, OpenDataset, Parts, Quantity, ReadPart, Unit, write_grid};
use sw_data::edit;
use sw_data_api::{ColumnNameOwned, DataError, DiskError, EntryChangeOwned, LimitOwned, PathError};
use sw_items::project_script::{STORED_SCRIPT_PATH, ScriptPurpose, StoredScriptOwned};
use sw_places::{Keeping, NotCopied, TakingIn};
use ww_api::prelude::*;

const NOTES: &str = "files/notes.md";

fn exists() -> DataError {
    DataError::Disk { why: DiskError::Exists }
}

fn put_script(bench: &Bench, name: &str, text: &str) {
    let script = StoredScriptOwned {
        id: 1,
        used_as: ScriptPurpose::Program,
        revision: 1,
        text: MaxLen::new(text.to_owned()).expect("short"),
    };
    let item = TypedItemOwned {
        ty: sw_items::type_ref_owned(STORED_SCRIPT_PATH),
        value: script.to_ww_bytes_owned().expect("encoded"),
    };
    let value = PathValueOwned {
        content: PathContentOwned::Typed(item),
        runs: Vec::new(),
        blobs: Vec::new(),
    };
    let put = PutPathOwned { path: format!("scripts/{name}"), value, moved_from: None };
    bench.store.edit_paths(vec![PathEditOwned::Put(put)]).expect("put");
}

#[test]
fn what_is_kept_comes_back_whole_into_another_project() {
    let bench = Bench::new();
    put_table(&bench.store, GAIN, &[1.0, 2.0]);
    put_file(&bench.store, NOTES, &vec![b'x'; 3 << 20]);
    put_script(&bench, "blink", "print(1);");
    let column = ColumnNameOwned(MaxLen::new("gain".to_owned()).expect("short"));
    let limits = vec![LimitOwned { column, lower: Some(0.0), upper: None }];
    let change = EntryChangeOwned {
        path: None,
        note: None,
        conditions: None,
        limits: Some(MaxLen::new(limits).expect("one")),
    };
    edit::set(&bench.store, maker().by, (GAIN, None), &change).expect("limited");
    bench.keep(&[GAIN, NOTES, "scripts/blink"], false).expect("kept");

    let other = Bench {
        store: crate::made::project(&bench.root.path().join("other.wwt")),
        ..bench
    };
    let scripts = other.take(&[on_pc(GAIN), on_pc(NOTES), on_pc("scripts/blink")], false).expect("taken");
    assert!(has_gains(&other.store, GAIN, &[1.0, 2.0]));
    let OpenDataset::Table(table) = sw_data::tables::open(&other.store, GAIN).expect("a table") else {
        panic!("a table");
    };
    assert_eq!(table.description().limits.len(), 1);
    assert_eq!(sw_data::files::find(&other.store, NOTES).expect("a file").len, 3 << 20);
    // its text is given to the caller, who puts it in as one that somebody typed
    assert_eq!(
        (scripts[0].name.as_str(), scripts[0].text.as_str(), scripts[0].used_as),
        ("blink", "print(1);", None)
    );
    assert!(other.store.path_value("scripts/blink").is_none());
}

#[test]
fn a_grid_of_complex_numbers_keeps_both_parts() {
    const MAP: &str = "data/map";
    let bench = Bench::new();
    let (axis, quantity) = (Axis::regular("x", "mm", 0.0, 1.0, 3), Quantity { name: "s".to_owned(), unit: Unit::from("V") });
    let new = NewGrid {
        path: MAP.to_owned(),
        replace: false,
        axes: vec![axis.expect("an axis")],
        quantities: vec![(quantity, Parts::Complex)],
        conditions: Default::default(),
        note: String::new(),
        by: maker().by,
        record: maker().record,
    };
    write_grid(&bench.store, new, |_, _| Ok(vec![1.0, -1.0, 2.0, -2.0, 3.0, -3.0])).expect("written");
    bench.keep(&[MAP], false).expect("kept");
    let other = Bench {
        store: crate::made::project(&bench.root.path().join("other.wwt")),
        ..bench
    };
    other.take(&[on_pc(MAP)], false).expect("taken");
    let OpenDataset::Grid(quantities) = sw_data::tables::open(&other.store, MAP).expect("a grid") else {
        panic!("a grid");
    };
    let cells = |part| quantities[0].cells(&CellBox::all(quantities[0].axes()), part).expect("cells");
    assert_eq!(cells(ReadPart::First), [1.0, 2.0, 3.0]);
    assert_eq!(cells(ReadPart::Imaginary), [-1.0, -2.0, -3.0]);
}

#[test]
fn what_is_there_stays_without_replace() {
    let bench = Bench::new();
    put_table(&bench.store, GAIN, &[1.0]);
    put_file(&bench.store, NOTES, b"old");
    put_script(&bench, "blink", "old");
    let all = [GAIN, NOTES, "scripts/blink"];
    bench.keep(&all, false).expect("kept");
    put_table(&bench.store, GAIN, &[2.0]);
    put_file(&bench.store, NOTES, b"new");
    for path in all {
        assert_eq!(bench.keep(&[path], false).expect_err(path), exists(), "{path}");
        let taken = bench.take(&[on_pc(path)], false).expect_err(path);
        assert_eq!(taken, DataError::Path { why: PathError::Taken }, "{path}");
    }
    assert_eq!(std::fs::read(bench.library(NOTES)).expect("read"), b"old");

    bench.keep(&all, true).expect("kept over");
    assert_eq!(std::fs::read(bench.library(NOTES)).expect("read"), b"new");
    put_table(&bench.store, GAIN, &[3.0]);
    bench.take(&[on_pc(GAIN)], true).expect("taken over");
    assert!(has_gains(&bench.store, GAIN, &[2.0]));
}

#[test]
fn a_stop_and_a_full_drive_leave_nothing_behind() {
    let bench = Bench::new();
    put_table(&bench.store, GAIN, &[1.0]);
    put_file(&bench.store, NOTES, b"notes");
    let keeping = |paths: &[&str]| Keeping::new(&bench.places, &bench.store, paths, false).expect("may be kept");
    let stopped = keeping(&[GAIN, NOTES]).write((&maker(), &room(u64::MAX)), &|_| None, &mut |_| ControlFlow::Break(()));
    assert_eq!(stopped, Err(NotCopied::Stopped));
    let full = keeping(&[NOTES]).write((&maker(), &room(2)), &|_| None, &mut |_| ControlFlow::Continue(()));
    assert!(matches!(
        full,
        Err(NotCopied::Refused { why: DataError::Disk { why: DiskError::NoRoom { .. } }, .. })
    ));
    assert!(bench.paths(sw_api_types::DataPlaceOwned::Pc).is_empty());
    let left: Vec<_> = std::fs::read_dir(bench.library("data/sweeps")).expect("a folder").collect();
    assert!(left.is_empty(), "{left:?}");

    bench.keep(&[NOTES], false).expect("kept");
    let other = crate::made::project(&bench.root.path().join("other.wwt"));
    let (taking, _) = TakingIn::new(&bench.places, &other, &[on_pc(NOTES)], false).expect("may be taken");
    let stopped = taking.write((&maker(), &room(u64::MAX)), &|_| {}, &mut |_| ControlFlow::Break(()));
    assert_eq!(stopped, Err(NotCopied::Stopped));
    assert!(other.path_value(NOTES).is_none());
}

#[test]
fn what_no_file_may_be_called_is_not_kept() {
    let bench = Bench::new();
    put_file(&bench.store, "files/i2c/pw0.json", b"{}");
    let refused = |why| DataError::Path { why };
    // a list there would be sent to a device
    assert_eq!(bench.keep(&["files/i2c/pw0.json"], false).expect_err("a list"), refused(PathError::ReadOnly));
    assert_eq!(bench.keep(&["files/../up"], false).expect_err("up"), refused(PathError::Malformed));
    assert_eq!(
        bench.keep(&["settings/timeline.fold_lanes"], false).expect_err("a setting"),
        refused(PathError::WrongRoot)
    );
    assert_eq!(bench.keep(&["data/none"], false).expect_err("nothing"), refused(PathError::NothingThere));
}
