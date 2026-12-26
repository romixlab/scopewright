//! Files of a project opened in another program.

use eventfull_core::{Actor, ActorId as StoreActor};
use eventfull_store::{Store, StoreOptions};
use std::path::Path;
use std::sync::Arc;
use sw_data::files::{FileWriter, media_type};
use sw_data::outside::{COPIES_MAX, Copies, why_not};
use sw_data_api::{DataError, DiskError, PathError};
use ww_si::Bytes;

const PDF: &[u8] = b"%PDF-1.7 text";

fn store(root: &Path, files: &[(&str, &[u8])]) -> Arc<Store> {
    let store = Arc::new(Store::open(&root.join("p.wwt"), StoreOptions::deterministic()).expect("a project"));
    for (path, bytes) in files {
        let mut file = FileWriter::begin(&store, path, false).expect("a free path");
        file.write(bytes).expect("written");
        file.finish(Actor { id: StoreActor(1), session: 0 }, None).expect("listed");
    }
    store
}

fn is_opened(name: &str, bytes: &[u8]) -> bool {
    why_not(name, media_type(name, bytes), Bytes::new(bytes.len() as u64)).is_none()
}

#[test]
fn only_kinds_without_programs_are_opened_and_only_where_the_bytes_agree() {
    let opened: [(&str, &[u8]); 7] = [
        ("a.pdf", PDF),
        ("a.PNG", b"\x89PNG\r\n\x1a\n...."),
        ("a.csv", b"a,b\n1,2"),
        ("a.txt", b"text"),
        ("a.json", b"{}"),
        ("a.docx", b"PK\x03\x04...."),
        ("filter.s2p", b"# GHz S MA R 50\n"),
    ];
    for (name, bytes) in opened {
        assert!(is_opened(name, bytes), "{name}");
    }
    let refused: [(&str, &[u8]); 14] = [
        ("a.exe", b"MZ.."),
        ("a.pdf.exe", b"MZ.."),
        ("a.pdf", b"MZ.."),
        ("a.txt", b"\x7fELF..."),
        ("a.txt", b"#!/bin/sh\n"),
        ("a.sh", b"echo"),
        ("a.py", b"print()"),
        ("a.desktop", b"[Desktop Entry]"),
        ("a.lnk", b"L\0\0\0"),
        ("a.html", b"<script>"),
        ("a.svg", b"<svg/>"),
        ("a.json", PDF),
        ("a.docm", b"PK\x03\x04...."),
        ("Makefile", b"all:"),
    ];
    for (name, bytes) in refused {
        assert!(!is_opened(name, bytes), "{name}");
    }
    assert!(why_not("a.pdf", "application/pdf", Bytes::new((1 << 30) + 1)).is_some(), "too large");
}

#[test]
fn the_copy_is_the_file_to_read_only_and_goes_with_the_project() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path(), &[("files/lab/report.pdf", PDF)]);
    let copies = Copies::default();
    let make = || copies.make(&store, "files/lab/report.pdf", root.path()).expect("a copy");
    let (one, two) = (make(), make());
    assert_ne!(one, two);
    for copy in [&one, &two] {
        assert_eq!(copy.file_name().and_then(|name| name.to_str()), Some("report.pdf"));
        assert_eq!(std::fs::read(copy).expect("readable"), PDF);
        assert!(std::fs::metadata(copy).expect("there").permissions().readonly());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
        assert_eq!((mode(&one), mode(one.parent().expect("a folder"))), (0o400, 0o700));
    }
    for _ in 0..COPIES_MAX - 1 {
        make();
    }
    assert!(!one.exists() && two.exists(), "the oldest goes for one more");
    copies.clear();
    assert!(!two.parent().expect("a folder").exists());
    let last = make();
    drop(copies);
    assert!(!last.exists());
}

#[test]
fn what_is_not_opened_leaves_no_copy() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path(), &[("files/run.sh", b"echo"), ("files/a.pdf", b"#!/bin/sh")]);
    let folder = root.path().join("copies");
    std::fs::create_dir(&folder).expect("a folder");
    let copies = Copies::default();
    let make = |path| copies.make(&store, path, &folder).expect_err("refused");
    let not_opened = DataError::Disk { why: DiskError::NotOpened };
    assert_eq!([make("files/run.sh"), make("files/a.pdf")], [not_opened, not_opened]);
    assert_eq!(make("files/no.pdf"), DataError::Path { why: PathError::NothingThere });
    assert_eq!(std::fs::read_dir(&folder).expect("there").count(), 0);
}
