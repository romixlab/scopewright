//! A file of this PC, read in parts as one of a project is.

use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_data::files::{FileSource as _, Reads, TextFile, media_type_from};
use sw_data::on_pc::PlainFile;
use sw_data_api::{PartContentOwned, PartWanted};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Index};

fn at() -> DataRefOwned {
    let path = MaxLen::new("files/log.txt".to_owned()).expect("short");
    DataRefOwned { place: DataPlaceOwned::Pc, path: DataPathOwned(path) }
}

fn lines_from(line: u64) -> PartWanted {
    PartWanted::LinesFrom { line: Index::new(line), lines: Count::new(2) }
}

fn text(content: PartContentOwned) -> String {
    match content {
        PartContentOwned::Text(text) => text.into_inner(),
        other => panic!("a text: {other:?}"),
    }
}

#[test]
fn a_file_of_this_pc_is_read_in_parts() {
    let root = tempfile::tempdir().expect("scratch");
    let path = root.path().join("log.txt");
    // longer than what is read at once
    let lines: String = (0..200_000).map(|line| format!("line {line}\n")).collect();
    std::fs::write(&path, &lines).expect("written");
    let file = PlainFile::open(&path).expect("a file");
    assert_eq!(file.size(), Bytes::new(lines.len() as u64));
    assert_eq!(media_type_from(&file, "files/log.txt").expect("read"), "text/plain");
    let part = Reads::default().part_of(&file, &at(), lines_from(150_000)).expect("read");
    assert_eq!(text(part.content), "line 150000\nline 150001\n");

    let mut all = Vec::new();
    loop {
        let part = file.read_at(Bytes::new(all.len() as u64)).expect("read");
        if part.is_empty() {
            break;
        }
        all.extend(part);
    }
    assert_eq!(all, lines.into_bytes());
    assert!(file.is_unchanged());
    std::fs::write(&path, "short").expect("written");
    assert!(!file.is_unchanged());
}

#[test]
fn a_text_is_read_as_a_file() {
    let part = Reads::default().part_of(&TextFile::new("one\ntwo\nthree\n"), &at(), lines_from(1)).expect("read");
    assert_eq!(text(part.content), "two\nthree\n");
}

#[test]
fn only_a_plain_file_is_opened() {
    let root = tempfile::tempdir().expect("scratch");
    assert!(PlainFile::open(root.path()).is_err());
    assert!(PlainFile::open(&root.path().join("none")).is_err());
    #[cfg(unix)]
    {
        let (file, link) = (root.path().join("file"), root.path().join("link"));
        std::fs::write(&file, "text").expect("written");
        std::os::unix::fs::symlink(&file, &link).expect("linked");
        assert!(PlainFile::open(&link).is_err());
    }
}
