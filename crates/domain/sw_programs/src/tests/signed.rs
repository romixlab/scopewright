//! Which signatures count for a program (DATA-23), and what the person's word does beside one. The keys are made for one test
//! and thrown away.

use super::made::{GRANTS, allowed, file, group, shape};
use crate::agreed::{Agreed, Signed};
use crate::held::waiting_readers;
use crate::judge::{self, One, Own, ProgramRow, rows};
use crate::signed::{BySignature, ModuleKeys, Signature, SignedFiles, Trust, module_text};
use crate::switched::{Switched, Turn};
use crate::{APP, Work};
use eventfull_module_api::{DeviceKind, DeviceOwned, PermissionKindOwned, PermissionOwned, ShapeOwned};
use eventfull_module_host::{AllowList, Found, Grants, ModuleFile, Place, Standing, read_module};
use minisign::{KeyAlgorithm, KeyPair};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use sw_modules::InUse;
use ww_si::Bytes;

pub(super) const MODULE: &str = "org.example.made";

pub(super) fn pair() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).expect("a throwaway key pair")
}

/// The keys of a build, and one it does not take: that of its nightlies.
pub(super) struct Keys {
    pub(super) release: KeyPair,
    pub(super) backup: KeyPair,
    pub(super) nightly: KeyPair,
}

impl Keys {
    pub(super) fn new() -> Self {
        Self { release: pair(), backup: pair(), nightly: pair() }
    }

    /// The two that a build takes.
    pub(super) fn of_build(&self) -> ModuleKeys {
        ModuleKeys::of(&self.release.pk.to_base64(), &self.backup.pk.to_base64()).expect("two public keys")
    }

    pub(super) fn trust(&self) -> Trust {
        Trust::new(Some(self.of_build()))
    }
}

/// The signature of `text` by `key`, as `minisign -S` writes it.
pub(super) fn signature(key: &KeyPair, text: &str) -> String {
    let made = minisign::sign(Some(&key.pk), &key.sk, text.as_bytes(), Some("timestamp:0\tfile:made"), None);
    made.expect("a signature").into_string()
}

/// The system of this PC, as a text names it.
fn here() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// The text the signature of `file` is made over.
pub(super) fn text(file: &ModuleFile) -> String {
    module_text(&file.program, &here()).expect("its files read")
}

fn signature_file(file: &ModuleFile) -> PathBuf {
    let mut name = file.program.clone().into_os_string();
    name.push(".minisig");
    name.into()
}

pub(super) fn put(file: &ModuleFile, signature: &str) {
    std::fs::write(signature_file(file), signature).expect("written");
}

/// The program at `program`, as a look finds it.
pub(super) fn found(program: &Path) -> One {
    One::from(Found {
        program: program.to_owned(),
        place: Place::Person,
        module: read_module(program),
    })
}

/// The row of `file` as it lies there now, beside `list` and what is `switched`, on a system that protects as `is_closed` says.
fn row_on(is_closed: bool, trust: &Trust, file: &ModuleFile, (list, switched): (&AllowList, Option<Switched>)) -> ProgramRow {
    let mut ones = [found(&file.program)];
    trust.look(&mut ones);
    let signed = Signed { files: SignedFiles::among(&ones), switched, is_closed };
    let agreed = Agreed::of(list.clone()).with(signed);
    let [row] = rows(&ones, &agreed, &Own::of(&InUse::own()), &[]).try_into().expect("one row");
    row
}

/// [`row_on`] a system that keeps programs out of the person's files, where nobody answered anything.
fn row(trust: &Trust, file: &ModuleFile) -> ProgramRow {
    row_on(true, trust, file, (&AllowList::default(), Some(Switched::default())))
}

fn standing(row: &ProgramRow) -> &Standing {
    &row.module.as_ref().expect("its files read").1
}

/// Why the signature of `file` does not count; the program must stand as one without.
fn unfit(trust: &Trust, file: &ModuleFile) -> String {
    let row = row(trust, file);
    assert_eq!(standing(&row), &Standing::New);
    assert!(!trust.is_signed(file), "nor at its start");
    match row.signature {
        Signature::Unfit(why) => why,
        other => panic!("it does not count: {other:?}"),
    }
}

/// A program on PATH that Scopewright signed needs no click, as one in the module folders (DATA-24).
#[test]
fn a_signed_program_on_path_is_allowed_without_a_question() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let made = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    put(&made, &signature(&keys.release, &text(&made)));
    let bin = super::made::bin(root.path(), "bin");
    let program = bin.join(format!("scopewright-made{}", std::env::consts::EXE_SUFFIX));
    for suffix in ["", ".shape", ".minisig"] {
        let with = |path: &Path| PathBuf::from(format!("{}{suffix}", path.display()));
        std::fs::copy(with(&made.program), with(&program)).expect("copied");
    }
    super::made::make_program(&program);

    let mut ones = Vec::new();
    crate::on_path::Listing::of(bin.as_os_str()).read(&mut ones);
    keys.trust().look(&mut ones);
    let signed = Signed {
        files: SignedFiles::among(&ones),
        switched: Some(Switched::default()),
        is_closed: true,
    };
    let rows = rows(&ones, &Agreed::of(AllowList::default()).with(signed), &Own::of(&InUse::own()), &[]);
    let [row] = rows.as_slice() else { panic!("one program: {rows:?}") };
    assert_eq!(row.place, judge::Place::Path);
    assert!(row.is_by_signature() && matches!(standing(row), Standing::Allowed(_)), "{row:?}");
}

/// `shape` with all a program may ask for but a device.
fn asking(mut shape: ShapeOwned) -> ShapeOwned {
    let ask = |kind| PermissionOwned {
        kind,
        required: true,
        reason: "It works on large tables.".to_owned(),
    };
    shape.needs.permissions = vec![
        ask(PermissionKindOwned::Memory(Bytes::new(3 << 30))),
        ask(PermissionKindOwned::TemporaryFiles(Bytes::new(1 << 20))),
        ask(PermissionKindOwned::Gpu),
        ask(PermissionKindOwned::Network),
    ];
    shape
}

const ALL: Grants = Grants {
    memory: Some(Bytes::new(3 << 30)),
    temporary_files: Some(Bytes::new(1 << 20)),
    gpu: true,
    network: true,
    openers: BTreeSet::new(),
    unprotected: false,
};

#[test]
fn a_signed_program_is_allowed_for_all_it_does_and_asks_for() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let file = file(root.path(), "a program", &asking(shape(MODULE, &Work::ALL)));
    let none = row(&trust, &file);
    assert_eq!((standing(&none), &none.signature), (&Standing::New, &Signature::None));
    for key in [&keys.release, &keys.backup] {
        put(&file, &signature(key, &text(&file)));
        let row = row(&trust, &file);
        assert_eq!(standing(&row), &Standing::Allowed(ALL));
        assert_eq!(row.signature, Signature::Fits(BySignature::Used));
        assert!(Work::ALL.into_iter().all(|work| row.is_in_use(work)) && row.not_asked().is_empty());
        assert!(!row.waits() && !row.waits_with_pipelines(), "nobody is asked");
        assert_eq!(row.listed, Some(Standing::New), "the list has nothing of it");
        assert!(trust.is_signed(&file));
    }
}

/// The text is written by hand: programs signed once must stay signed.
#[test]
fn the_text_names_its_purpose_the_module_the_system_and_both_files() {
    use sha2::{Digest as _, Sha256};
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    let hash = |path: &Path| {
        let bytes: [u8; 32] = Sha256::digest(std::fs::read(path).expect("it reads")).into();
        bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>()
    };
    let (program, says) = (hash(&file.program), hash(&file.program.with_extension("shape")));
    let expected =
        format!("scopewright module v1\nid {MODULE}\nversion 1.0.0\ntarget linux-x86_64\nprogram-sha256 {program}\nshape-sha256 {says}\n");
    assert_eq!(module_text(&file.program, "linux-x86_64").expect("its files read"), expected);
    for target in [
        "",
        "linux",
        "linux-",
        "Linux-x86_64",
        "linux-x86_64\nid a.b",
        "x86_64-unknown-linux-gnu",
    ] {
        assert!(module_text(&file.program, target).is_err(), "{target:?}");
    }
}

#[test]
fn a_text_with_any_field_changed_does_not_count() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    let text = text(&file);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 6);
    for at in 0..lines.len() {
        let mut other: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
        // another version, module, system, hash or purpose: one character more, or the last one another
        let line = other[at].clone();
        let end = if line.ends_with('0') { "1" } else { "0" };
        other[at] = format!("{}{end}", &line[..line.len() - 1]);
        let other = format!("{}\n", other.join("\n"));
        assert_ne!(other, text);
        put(&file, &signature(&keys.release, &other));
        let why = unfit(&trust, &file);
        assert!(why.contains("other files, or of another module, version or system"), "{}: {why}", lines[at]);
    }
    put(&file, &signature(&keys.release, &text));
    assert!(row(&trust, &file).is_by_signature(), "the text itself does");
}

#[test]
fn a_signature_of_anything_else_does_not_count() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    let program = std::fs::read_to_string(&file.program).expect("text");
    let manifest = r#"{"app":"scopewright","channel":"stable","serial":41}"#;
    for signed in [manifest, program.as_str()] {
        put(&file, &signature(&keys.release, signed));
        unfit(&trust, &file);
    }

    let other_root = tempfile::tempdir().expect("a scratch folder");
    let other = super::made::file(other_root.path(), "a program", &shape("org.example.other", &[Work::Step]));
    put(&file, &signature(&keys.release, &text(&other)));
    unfit(&trust, &file);
}

#[test]
fn the_key_of_the_nightlies_and_a_strangers_do_not_count() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    for key in [&keys.nightly, &pair()] {
        put(&file, &signature(key, &text(&file)));
        let why = unfit(&trust, &file);
        assert!(why.contains("not Scopewright's"), "{why}");
    }
    put(&file, &signature(&keys.release, &text(&file)));
    let why = unfit(&Trust::new(None), &file);
    assert!(why.contains("has no key"), "a build without keys allows nothing: {why}");
}

#[test]
fn a_signature_file_that_does_not_read_is_named() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    let long = "x".repeat(5000);
    for (says, why) in [("", "no minisign"), ("no signature\n", "no minisign"), (long.as_str(), "too long")] {
        put(&file, says);
        let told = unfit(&trust, &file);
        assert!(told.contains(why), "{told}");
    }
    std::fs::remove_file(signature_file(&file)).expect("there");
    std::fs::create_dir(signature_file(&file)).expect("a folder in its place");
    assert!(unfit(&trust, &file).contains("no plain file"));
}

#[test]
fn changed_files_and_a_signature_that_is_gone_count_no_more() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let says = shape(MODULE, &[Work::Step]);
    let signed = file(root.path(), "a program", &says);
    let signature = signature(&keys.release, &text(&signed));
    put(&signed, &signature);
    assert!(row(&trust, &signed).is_by_signature() && trust.is_signed(&signed));
    std::fs::remove_file(signature_file(&signed)).expect("there");
    assert!(!trust.is_signed(&signed), "a start sees it without another look");

    put(&signed, &signature);
    for (bytes, says) in [("another one", says.clone()), ("a program", asking(says))] {
        unfit(&trust, &file(root.path(), bytes, &says));
    }
}

/// Another copy of a signed program is one without a signature, which a look beside the first must not blur.
#[test]
fn a_copy_without_its_signature_is_not_signed() {
    let (root, other) = (tempfile::tempdir().expect("a scratch folder"), tempfile::tempdir().expect("a scratch folder"));
    let keys = Keys::new();
    let trust = keys.trust();
    let says = shape(MODULE, &[Work::Step]);
    let (copy, signed) = (file(other.path(), "a program", &says), file(root.path(), "a program", &says));
    assert_eq!(copy.hash, signed.hash);
    put(&signed, &signature(&keys.release, &text(&signed)));
    let mut ones = [found(&copy.program), found(&signed.program)];
    trust.look(&mut ones);
    let files = SignedFiles::among(&ones);
    assert!(!files.contains(&copy) && files.contains(&signed));
    assert!(!trust.is_signed(&copy) && trust.is_signed(&signed));
}

#[test]
fn what_the_person_turned_off_stays_off_for_a_newer_version() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let mut switched = Switched::default();
    switched.turn(MODULE, Turn::Off);
    for bytes in ["a program", "a newer one"] {
        let file = file(root.path(), bytes, &shape(MODULE, &[Work::Step]));
        put(&file, &signature(&keys.release, &text(&file)));
        let row = row_on(true, &trust, &file, (&AllowList::default(), Some(switched.clone())));
        assert_eq!((standing(&row), &row.signature), (&Standing::New, &Signature::Fits(BySignature::Off)));
        assert!(row.waits(), "the person is asked");
    }
    let file = file(root.path(), "a newer one", &shape(MODULE, &[Work::Step]));
    let unread = row_on(true, &trust, &file, (&AllowList::default(), None));
    assert_eq!((standing(&unread), &unread.signature), (&Standing::New, &Signature::Fits(BySignature::Unread)));
}

#[test]
fn what_the_person_answered_before_counts_more_than_a_signature() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let mut says = asking(shape(MODULE, &[Work::Export]));
    for asked in &mut says.needs.permissions {
        asked.required = false;
    }
    let older = file(root.path(), "an older one", &says);
    let mut list = AllowList::default();
    allowed(&mut list, &older);
    let by_list = |file: &ModuleFile, list: &AllowList| {
        put(file, &signature(&keys.release, &text(file)));
        row_on(true, &trust, file, (list, Some(Switched::default())))
    };
    // these very files, then a later version of them: all was refused
    let row = by_list(&older, &list);
    assert_eq!(
        (standing(&row), &row.signature),
        (&Standing::Allowed(GRANTS), &Signature::Fits(BySignature::Refused))
    );
    let newer = file(root.path(), "a newer one", &says);
    let row = by_list(&newer, &list);
    assert!(matches!(standing(&row), Standing::Changed { .. }), "it is asked about");
    assert_eq!(row.signature, Signature::Fits(BySignature::Refused));

    // an old answer that no longer reads may have been a refusal
    let void = AllowList::parse(&format!("void  {MODULE}\n")).expect("a list").list;
    assert_eq!(by_list(&newer, &void).signature, Signature::Fits(BySignature::Refused));

    // one that was allowed what it asked for goes on, and so does its next version
    let plain = shape(MODULE, &[Work::Export]);
    let older = file(root.path(), "an older one", &plain);
    let mut list = AllowList::default();
    allowed(&mut list, &older);
    let row = by_list(&file(root.path(), "a newer one", &plain), &list);
    assert!(row.is_by_signature());
    assert_eq!(row.others.get(), 1, "the older one stays allowed, and the page says so");
}

/// The signature counts like that of the app, which can do all the person can (DATA-23).
#[test]
fn a_signed_program_runs_also_where_the_system_protects_nothing() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Export]));
    put(&file, &signature(&keys.release, &text(&file)));
    let row = |list: &AllowList, switched| row_on(false, &trust, &file, (list, Some(switched)));
    let unprotected = Standing::Allowed(Grants { unprotected: true, ..Grants::default() });
    assert_eq!(standing(&row(&AllowList::default(), Switched::default())), &unprotected);

    let mut off = Switched::default();
    off.turn(MODULE, Turn::Off);
    assert_eq!(standing(&row(&AllowList::default(), off)), &Standing::New, "turned off holds here too");

    let taken = format!("{}  {MODULE}\n  unprotected refused\n", file.hash);
    let taken = AllowList::parse(&taken).expect("a list").list;
    let row = row(&taken, Switched::default());
    assert_eq!(row.signature, Signature::Fits(BySignature::Refused), "the person took that back");
}

#[test]
fn a_signature_gives_no_device_and_takes_no_name_of_the_app() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let signed = |says: &ShapeOwned| {
        let file = file(root.path(), "a program", says);
        put(&file, &signature(&keys.release, &text(&file)));
        row(&trust, &file)
    };
    let mut says = shape(MODULE, &[Work::Step]);
    let device = DeviceOwned { kind: DeviceKind::Serial, label: "A meter".to_owned() };
    says.needs.permissions = vec![PermissionOwned {
        kind: PermissionKindOwned::Device(device),
        required: false,
        reason: "Reads the meter.".to_owned(),
    }];
    let row = signed(&says);
    assert_eq!(row.signature, Signature::Fits(BySignature::TooMuch));
    assert!(row.refusal.is_some() && !row.is_in_use(Work::Step));

    let row = signed(&shape(APP, &[Work::Step]));
    assert!(
        row.refusal.is_some_and(|why| why.contains("Scopewright's own")),
        "it stands in the way of the app's own"
    );

    // one that continues an id of the app is no stranger's that looks like it
    let like = format!("{}.made", InUse::own().readers[0].id);
    let mut says = shape(&like, &[Work::Read]);
    says.groups.push(group(&like));
    let row = signed(&says);
    assert!(!row.is_like_own && row.is_in_use(Work::Read));
}

#[test]
fn a_signed_reader_the_person_turned_off_does_not_wait_for_them() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let trust = keys.trust();
    let file = file(root.path(), "made", &shape(MODULE, &[Work::Read]));
    let waits = |switched: Switched| {
        let row = row_on(true, &trust, &file, (&AllowList::default(), Some(switched)));
        waiting_readers(&found(&file.program), &row).is_some()
    };
    assert!(waits(Switched::default()), "without a signature it waits");
    put(&file, &signature(&keys.release, &text(&file)));
    assert!(!waits(Switched::default()), "its signature allows it");
    let mut switched = Switched::default();
    switched.turn(MODULE, Turn::Off);
    assert!(!waits(switched), "its importers are gone from the menu");
}
