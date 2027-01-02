//! Files that are damaged, or that have something no known file has.

use exact_units::Bytes;
use sw_import_labspec::{BLOCKS_MAX, CodePage, FILE_MAX, LabspecError, read};

use crate::fuzzed::check;
use crate::writer::{Column, File, block, param, table, text};

fn refused(file: &File) -> LabspecError {
    read(&file.bytes(), CodePage::default()).expect_err("a file to refuse")
}

/// A name and what is wrong with the file.
type Case = (&'static str, fn(&mut File));

#[test]
fn what_no_known_file_has_is_named() {
    let cases: [Case; 14] = [
        ("byte 10: the first number of the version is 2, which is not known; known is 1", |f| {
            f.version = [2, 1]
        }),
        ("byte 14: the second number of the version is 3, which is not known; known is 1", |f| {
            f.version = [1, 3]
        }),
        ("the class of the first block is \"Volume\"", |f| f.class = b"Volume"),
        ("the kind of the first block is \"Map\"", |f| f.kind = b"Map"),
        ("the kind of the curve's values is 5", |f| f.value_kind = 5),
        ("the number of points is 1,", |f| f.points = 1),
        ("the number of points is 16384,", |f| f.points = 16_384),
        ("the number of curves is 7", |f| f.curves = 7),
        ("the names of the axes is a list of 3", |f| f.axes.push(b"Y")),
        ("the units of the axes is a list of 1", |f| f.units = vec![b"1/cm"]),
        ("the number of axis kinds is 3", |f| f.axis_kinds.push(0)),
        ("the kind of the x axis is 65536", |f| f.axis_kinds = vec![0x1_0000, 0]),
        ("the kind of the y axis is 1", |f| f.axis_kinds = vec![0x2_0000, 1]),
        ("the number of ends of the axes is 6", |f| f.ends = vec![0.0; 6]),
    ];
    for (says, change) in cases {
        let mut file = File::full();
        change(&mut file);
        let error = refused(&file);
        assert!(matches!(error, LabspecError::Unseen { .. }), "{says}: {error:?}");
        assert!(error.to_string().contains(says), "{error}");
    }
}

#[test]
fn what_contradicts_itself_is_refused() {
    let mut file = File::full();
    file.curve_len = 16;
    assert!(
        matches!(refused(&file), LabspecError::Disagree { says: 16, expected: 20, .. }),
        "{}",
        refused(&file)
    );

    let more = table(b"Param", &[b"Name"], &[(b"Value", Column::Texts(0, vec![b"a", b"b"]))]);
    assert!(matches!(refused(&File::new(vec![more])), LabspecError::Disagree { says: 2, expected: 1, .. }));

    let mut file = File::full();
    file.children -= 1;
    assert!(matches!(refused(&file), LabspecError::Left { what: "the last block", .. }), "{}", refused(&file));

    let mut file = File::full();
    file.ends = vec![f32::NAN, 1.0, 0.0, 0.0];
    assert!(matches!(refused(&file), LabspecError::Axis { .. }), "{}", refused(&file));
}

#[test]
fn a_block_that_is_not_known_inside_is_refused() {
    let kind = table(b"Acq", &[b"Laser"], &[(b"Value", Column::Kind(9))]);
    let error = refused(&File::new(vec![kind]));
    assert!(error.to_string().contains("the kind of a table's column is 0x9"), "{error}");

    let parent = block([b"Baseline", b"", b""], &[], 1);
    let error = refused(&File::new(vec![parent]));
    assert!(error.to_string().contains("the number of blocks inside a block is 1"), "{error}");

    let longer = block([b"Table", b"Param", b"Param"], &[0; 7], 0);
    assert!(matches!(refused(&File::new(vec![longer])), LabspecError::Left { what: "a block", .. }));

    let error = refused(&File::new(vec![param(); BLOCKS_MAX + 1]));
    assert!(error.to_string().contains("the number of blocks is 65"), "{error}");
}

/// Lengths of 255 and 65535 may say that a longer length follows; no known file has one.
#[test]
fn a_length_that_may_go_on_is_refused() {
    let long_text = [&[255], &[b'a'; 300][..]].concat();
    let mut file = File::new(Vec::new()).bytes();
    file.splice(18..29, long_text);
    let error = read(&file, CodePage::default()).expect_err("a long text");
    assert!(error.to_string().starts_with("byte 18: a block's class is a text of 255 bytes or more"), "{error}");

    let body = [&u16::MAX.to_le_bytes()[..], &vec![0; 70_000]].concat();
    let error = refused(&File::new(vec![block([b"Table", b"Param", b"Param"], &body, 0)]));
    assert!(error.to_string().contains("a list of 65535 items or more"), "{error}");
}

/// A length may promise far more than the file has: no memory is taken for it.
#[test]
fn a_length_past_the_end_is_refused() {
    let head = [text(b"Table"), text(b"Param"), text(b"Param"), u32::MAX.to_le_bytes().to_vec()].concat();
    let file = File::new(vec![head]);
    let size = file.bytes().len() as u64;
    let expected = LabspecError::Short {
        at: Bytes::new(size),
        what: "the length of a block",
        needs: Bytes::new(u32::MAX.into()),
        left: Bytes::new(0),
    };
    assert_eq!(refused(&file), expected);

    let rows = block([b"Table", b"Param", b"Param"], &60_000_u16.to_le_bytes(), 0);
    assert!(matches!(refused(&File::new(vec![rows])), LabspecError::Short { needs, .. } if needs.get() == 60_000));
}

#[test]
fn a_file_that_is_none_or_too_large_is_refused() {
    for file in [&b""[..], b"NGS", b"100\t5\r\n"] {
        assert_eq!(read(file, CodePage::default()), Err(LabspecError::NotLabspec));
    }
    let mut file = File::full().bytes();
    file.resize(FILE_MAX.get() as usize + 1, 0);
    assert!(matches!(read(&file, CodePage::default()), Err(LabspecError::TooLarge { .. })));
}

#[test]
fn a_file_cut_anywhere_is_refused() {
    let file = File::full().bytes();
    for len in 0..file.len() {
        assert!(check(&file[..len]).is_none(), "a file cut at byte {len} was read");
    }
}

#[test]
fn a_file_with_any_byte_changed_never_panics() {
    let file = File::full().bytes();
    for at in 0..file.len() {
        for byte in [0, 1, 0x7f, 0x80, 0xff] {
            let mut damaged = file.clone();
            damaged[at] = byte;
            check(&damaged);
        }
    }
}
