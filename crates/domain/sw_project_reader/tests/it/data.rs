//! The Data page of a whole project.

use crate::Made;
use sw_project_reader::{ConditionValue, EntryKind, ErrorKind, NoteKind, ReadPart, Values};
use sw_py_testkit::{PICTURE, STARTED, TABLE_ROWS, TEXT, level};

#[test]
fn the_entries_are_listed_by_path() {
    let made = Made::new();
    let entries = made.whole().entries().expect("listed");
    let told: Vec<_> = entries.iter().map(|entry| (entry.path.as_str(), &entry.kind)).collect();
    let expected = [
        ("data/maps/level", &EntryKind::Grid),
        ("data/sweeps/gain", &EntryKind::Table),
        ("data/sweeps/open", &EntryKind::Table),
        ("files/dot.png", &EntryKind::Picture),
        ("files/note.txt", &EntryKind::File),
    ];
    assert_eq!(told, expected);
}

#[test]
fn a_table_comes_as_columns_with_its_missing_cells() {
    let made = Made::new();
    let table = made.whole().table("data/sweeps/gain").expect("a table");
    assert_eq!((table.rows(), table.notes()), (TABLE_ROWS as u64, &[][..]));
    let conditions = table.conditions();
    assert!(matches!(&conditions[0].value, ConditionValue::Number { value, unit } if *value == 3.3 && unit.symbol() == "V"));
    let read = table.read(None).expect("read");
    let gains = read.get("gain").expect("a column");
    assert_eq!(gains.unit, "dB");
    assert_eq!(gains.values, Values::F64(vec![Some(0.0), Some(-0.5), None, Some(-1.5), Some(-2.0), Some(-2.5)]));
    let Some(Values::Text(remarks)) = read.get("remark").map(|column| &column.values) else {
        panic!("the remarks are texts: {read:?}")
    };
    assert_eq!((remarks[1].as_deref(), remarks[3].as_deref()), (Some("row 1"), None));
    let Some(Values::Moment(days)) = read.get("day").map(|column| &column.values) else {
        panic!("the days are dates: {read:?}")
    };
    assert_eq!(days[0], Some(STARTED));
    let one = table.read(Some(&["gain".to_owned()])).expect("read");
    assert_eq!(one.all().len(), 1);
    assert!(table.read(Some(&["loss".to_owned()])).is_err());
}

#[test]
fn a_table_whose_writer_went_away_says_so() {
    let made = Made::new();
    let table = made.whole().table("data/sweeps/open").expect("a table");
    assert_eq!(table.notes().iter().map(|note| note.kind).collect::<Vec<_>>(), [NoteKind::Unfinished]);
}

#[test]
fn a_grid_comes_with_its_axes_the_last_running_fastest() {
    let made = Made::new();
    let grid = made.whole().grid("data/maps/level").expect("a grid");
    let axes = grid.axes();
    assert_eq!(
        (axes[0].places.as_slice(), axes[1].places.as_slice()),
        (&[0.0, 0.5, 1.0][..], &[0.0, 1.0, 3.0, 10.0][..])
    );
    let mut cells = vec![0.0; grid.cells()];
    grid.read_into(0, ReadPart::First, &mut cells).expect("read");
    let expected: Vec<f64> = (0..3).flat_map(|x| (0..4).map(move |y| level(x, y))).collect();
    assert_eq!(cells.len(), expected.len());
    assert!(
        cells
            .iter()
            .zip(&expected)
            .all(|(cell, expected)| cell == expected || (cell.is_nan() && expected.is_nan()))
    );
    assert!(grid.read_into(0, ReadPart::Imaginary, &mut cells).is_err(), "its cells are real");
}

#[test]
fn a_file_comes_as_its_bytes() {
    let made = Made::new();
    let project = made.whole();
    for (path, bytes) in [("files/note.txt", TEXT), ("files/dot.png", PICTURE)] {
        let file = project.file(path).expect("a file");
        let mut read = vec![0; file.room().expect("a small file")];
        file.read_into(&mut read).expect("read");
        assert_eq!(read, bytes, "{path}");
    }
    assert_eq!(project.file("files/dot.png").expect("a file").media_type(), Some("image/png"));
}

#[test]
fn what_is_not_there_or_of_another_kind_is_refused() {
    let made = Made::new();
    let project = made.whole();
    assert_eq!(project.table("data/none").expect_err("nothing there").kind(), ErrorKind::Unknown);
    assert_eq!(project.table("data/maps/level").expect_err("a grid").kind(), ErrorKind::Refused);
    assert_eq!(project.grid("data/sweeps/gain").expect_err("a table").kind(), ErrorKind::Refused);
    assert_eq!(project.file("data/sweeps/gain").expect_err("a table").kind(), ErrorKind::Refused);
}
