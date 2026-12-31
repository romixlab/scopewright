//! Which list of withdrawn programs counts (DATA-23), and what one does to a program. The keys are made for one test and thrown
//! away.

use super::made::{GRANTS, allowed, file, shape};
use super::signed::{Keys, MODULE, found, pair, put, signature, text};
use crate::Work;
use crate::agreed::{Agreed, Signed};
use crate::held::waiting_readers;
use crate::judge::{Own, ProgramRow, rows};
use crate::known::{Barred, Known};
use crate::places::{Places, write_known};
use crate::signed::{BySignature, Signature, SignedFiles};
use crate::switched::Switched;
use crate::withdrawals::{Withdrawals, WithdrawnTexts};
use crate::withdrawn::{WITHDRAWN_BYTES_MAX, Withdrawal, WithdrawnList, withdraw};
use eventfull_module_host::{AllowList, ModuleFile, Standing};
use std::sync::Arc;
use sw_modules::InUse;
use sw_paths::Folders;
use ww_si::Nanos;

const SINCE: &str = "2026-12-31";
const REASON: &str = "It writes past the end of a table.";

/// The list with number `number` that names no program.
fn empty(number: u64) -> String {
    format!("scopewright withdrawn modules v1\nnumber {number}\n")
}

/// The list with number `number` that names `file`, written by hand: lists signed once must stay lists.
fn naming(file: &ModuleFile, number: u64) -> String {
    let entry = format!("program {}\nid {MODULE}\nversion 1.0.0\nsince {SINCE}\nreason {REASON}\n", file.hash);
    format!("{}{entry}", empty(number))
}

fn at(seconds: i64) -> Nanos<i64> {
    Nanos::new(seconds * 1_000_000_000)
}

/// Whether `lists` takes `list`, signed by the release key of `keys`, at `now`.
fn take(lists: &Withdrawals, keys: &Keys, list: &str, now: i64) -> bool {
    let signature = signature(&keys.release, list);
    lists.take(WithdrawnTexts { list, signature: &signature }, at(now))
}

/// The number of the list in use.
fn number(lists: &Withdrawals) -> Option<String> {
    lists.now();
    lists.state().number.map(|number| number.to_string())
}

fn places() -> (tempfile::TempDir, Places) {
    let root = tempfile::tempdir().expect("a scratch folder");
    let places = Places::of(&Folders::under(root.path().to_owned()));
    (root, places)
}

#[test]
fn a_list_is_read_back_byte_for_byte_and_no_other_form_is() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    let text = naming(&file, 7);
    let list = WithdrawnList::parse(&text).expect("a list");
    assert_eq!((list.to_text(), list.number().to_string()), (text.clone(), "7".to_owned()));
    let named = list.of(&file.hash).expect("named");
    let Withdrawal { module, version, since, reason } = named;
    assert_eq!((module.as_str(), version.as_str(), reason.as_str()), (MODULE, "1.0.0", REASON));
    assert_eq!(since.to_string(), SINCE);

    let entry = &text[empty(7).len()..];
    for other in [
        String::new(),
        text.trim_end().to_owned(),
        format!("{text}\n"),
        format!("{text}{entry}"),
        text.replace('\n', "\r\n"),
        text.replace("withdrawn modules v1", "withdrawn modules v2"),
        text.replace("scopewright withdrawn modules", "scopewright module"),
        text.replace("number 7", "number 0"),
        text.replace("number 7", "number 07"),
        text.replace("number 7", "number +7"),
        text.replace("number 7", "number 18446744073709551616"),
        text.replace(MODULE, "Made"),
        text.replace("version 1.0.0", "version "),
        text.replace(SINCE, "2026-02-29"),
        text.replace(SINCE, "2026-13-01"),
        text.replace(SINCE, "31.12.2026"),
        text.replace(REASON, "\u{202e}hidden"),
        text.replace(REASON, &"x".repeat(301)),
        text.replace("reason ", "why "),
        text.replace("program ", "program A"),
        format!("{}{}", empty(7), "x".repeat(WITHDRAWN_BYTES_MAX)),
    ] {
        assert!(WithdrawnList::parse(&other).is_err(), "{other:?}");
    }
    assert!(WithdrawnList::parse(&text.replace(SINCE, "2028-02-29")).is_ok(), "a leap year");
}

#[test]
fn the_release_tools_write_the_next_list_with_a_higher_number() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let one = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    let first = withdraw(None, std::slice::from_ref(&one.program), (SINCE, REASON)).expect("the first list");
    assert_eq!(first, naming(&one, 1));

    let other_root = tempfile::tempdir().expect("a scratch folder");
    let other = file(other_root.path(), "another", &shape("org.example.other", &[Work::Step]));
    let second = withdraw(Some(&first), std::slice::from_ref(&other.program), ("2027-01-02", "It hangs.")).expect("the second list");
    let list = WithdrawnList::parse(&second).expect("a list");
    assert_eq!(list.number().to_string(), "2");
    assert!(list.of(&one.hash).is_some() && list.of(&other.hash).is_some(), "the first one stays withdrawn");

    for (old, programs, about) in [
        (Some("no list\n"), vec![one.program.clone()], (SINCE, REASON)),
        (None, vec![], (SINCE, REASON)),
        (None, vec![root.path().join("nothing")], (SINCE, REASON)),
        (None, vec![one.program.clone()], ("today", REASON)),
        (None, vec![one.program.clone()], (SINCE, "")),
        (None, vec![one.program.clone()], (SINCE, "two\nlines")),
    ] {
        assert!(withdraw(old, &programs, about).is_err(), "{about:?}");
    }
}

#[test]
fn only_the_release_key_and_its_backup_sign_a_list_and_nothing_else_they_signed_is_one() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    let list = naming(&file, 1);
    let build = keys.of_build();
    for key in [&keys.release, &keys.backup] {
        assert!(build.withdrawn(&list, &signature(key, &list)).is_ok());
    }
    for key in [&keys.nightly, &pair()] {
        let why = build.withdrawn(&list, &signature(key, &list)).expect_err("a key of no list");
        assert!(why.contains("not Scopewright's"), "{why}");
    }
    let of_module = signature(&keys.release, &text(&file));
    assert!(build.withdrawn(&list, &of_module).is_err(), "a module's signature over a list");
    assert!(build.withdrawn(&text(&file), &of_module).is_err(), "a module's text with its own signature");
    let manifest = r#"{"app":"scopewright","channel":"stable","serial":41}"#;
    assert!(build.withdrawn(manifest, &signature(&keys.release, manifest)).is_err(), "a release");
    for none in ["", "no signature\n", &"x".repeat(5000)] {
        assert!(build.withdrawn(&list, none).is_err(), "unsigned");
    }

    // and the signature of a list allows no program
    put(&file, &signature(&keys.release, &list));
    let mut ones = [found(&file.program)];
    keys.trust().look(&mut ones);
    assert!(SignedFiles::among(&ones).is_empty());
}

#[test]
fn an_older_a_damaged_and_an_unsigned_list_leave_the_last_good_one_and_say_so() {
    let (_root, places) = places();
    let keys = Keys::new();
    let lists = Withdrawals::new(places, Some(keys.of_build()), None);
    assert_eq!((number(&lists), lists.state().notice), (None, None));
    assert!(take(&lists, &keys, &empty(5), 10), "the first one");
    assert_eq!((number(&lists), lists.state().refreshed), (Some("5".to_owned()), Some(at(10))));

    assert!(!take(&lists, &keys, &empty(4), 20));
    let state = lists.state();
    assert!(
        state.notice.as_ref().is_some_and(|why| why.contains("older") && why.contains("Number 5 stays")),
        "{state:?}"
    );
    assert_eq!(state.refreshed, Some(at(10)), "an older one refreshes nothing");

    let good = signature(&keys.release, &empty(6));
    for (list, signature) in [
        (empty(7), good.clone()),
        (empty(6), String::new()),
        (String::new(), good.clone()),
        (empty(6), signature(&keys.nightly, &empty(6))),
    ] {
        assert!(!lists.take(WithdrawnTexts { list: &list, signature: &signature }, at(30)));
        assert!(lists.state().notice.is_some(), "{list:?}");
        assert_eq!(number(&lists).as_deref(), Some("5"));
    }

    assert!(!take(&lists, &keys, &empty(5), 40), "the same one again is no other");
    assert_eq!((lists.state().refreshed, lists.state().notice), (Some(at(40)), None), "but it is refreshed");
    assert!(take(&lists, &keys, &empty(6), 50));
    assert_eq!(number(&lists).as_deref(), Some("6"));
}

#[test]
fn two_lists_of_one_number_are_not_the_same() {
    let (root, places) = places();
    let keys = Keys::new();
    let lists = Withdrawals::new(places, Some(keys.of_build()), None);
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    assert!(take(&lists, &keys, &naming(&file, 3), 1));
    assert!(!take(&lists, &keys, &empty(3), 2));
    assert!(lists.state().notice.is_some_and(|why| why.contains("same number")));
    assert!(lists.bars(&file.hash), "the one held stays");
}

#[test]
fn the_highest_of_the_kept_list_and_the_one_of_the_app_counts_after_a_start() {
    let (_root, places) = places();
    let keys = Keys::new();
    let own = |number| Some((empty(number), signature(&keys.release, &empty(number))));
    let start = |list| Withdrawals::new(places.clone(), Some(keys.of_build()), list);
    assert!(take(&start(None), &keys, &empty(5), 10));

    let older_app = start(own(4));
    assert_eq!((number(&older_app).as_deref(), older_app.state().refreshed), (Some("5"), Some(at(10))));
    assert_eq!(number(&start(own(6))).as_deref(), Some("6"), "a newer app brings a newer list");
    // a list between the two is older than what this app holds
    assert!(!take(&start(own(6)), &keys, &empty(5), 20));

    let whole = std::fs::read_to_string(places.withdrawn()).expect("kept");
    for damaged in [
        "",
        "refreshed 1\n",
        &whole.replace("number 5", "number 9"),
        &whole[..whole.len() / 2],
    ] {
        std::fs::write(places.withdrawn(), damaged).expect("written over");
        let lists = start(own(4));
        assert_eq!(number(&lists).as_deref(), Some("4"), "the one of the app: {damaged:?}");
        assert!(lists.state().notice.is_some_and(|why| why.contains("does not count")));
    }
    let bad = start(Some((empty(8), signature(&keys.nightly, &empty(8)))));
    assert!(number(&bad).is_none() && bad.state().notice.is_some_and(|why| why.contains("came with Scopewright")));
}

#[test]
fn a_running_scopewright_takes_what_another_one_got() {
    let (_root, places) = places();
    let keys = Keys::new();
    let [one, other] = [(); 2].map(|()| Withdrawals::new(places.clone(), Some(keys.of_build()), None));
    assert_eq!(number(&other), None);
    assert!(take(&one, &keys, &empty(5), 10));
    assert_eq!(number(&other).as_deref(), Some("5"));
}

#[test]
fn a_program_that_the_person_allowed_after_that_runs_on() {
    let (root, places) = places();
    let keys = Keys::new();
    let lists = Withdrawals::new(places.clone(), Some(keys.of_build()), None);
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    assert!(!lists.bars(&file.hash), "no list names it");
    assert!(take(&lists, &keys, &naming(&file, 1), 1) && lists.bars(&file.hash));
    let mut known = Known::default();
    known.allow(&file.hash, lists.now().expect("a list").of(&file.hash).expect("named"));
    write_known(&places, &known).expect("written");
    assert!(!lists.bars(&file.hash));
}

#[test]
fn a_build_without_keys_takes_no_list() {
    let (_root, places) = places();
    let keys = Keys::new();
    let lists = Withdrawals::new(places, None, None);
    assert!(!take(&lists, &keys, &empty(1), 1));
    assert!(number(&lists).is_none() && lists.state().notice.is_some_and(|why| why.contains("no key")));
}

/// The row of `file` beside `list`, where it is withdrawn and the person knows what `known` says.
fn row(keys: &Keys, file: &ModuleFile, (list, known): (&AllowList, Known)) -> ProgramRow {
    let mut ones = [found(&file.program)];
    keys.trust().look(&mut ones);
    let signed = Signed {
        files: SignedFiles::among(&ones),
        switched: Some(Switched::default()),
        is_closed: true,
    };
    let withdrawn = WithdrawnList::parse(&naming(file, 1)).expect("a list");
    let barred = Barred { list: Some(Arc::new(withdrawn)), known };
    let agreed = Agreed::of(list.clone()).with(signed).with_barred(barred);
    let [row] = rows(&ones, &agreed, &Own::of(&InUse::own()), &[]).try_into().expect("one row");
    row
}

fn standing(row: &ProgramRow) -> &Standing {
    &row.module.as_ref().expect("its files read").1
}

#[test]
fn a_withdrawn_program_is_allowed_by_no_signature_and_by_no_older_click() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Export]));
    let mut list = AllowList::default();
    let copy = row(&keys, &file, (&list, Known::default()));
    assert!(copy.is_barred() && copy.signature == Signature::None, "also a copy without its signature");

    put(&file, &signature(&keys.release, &text(&file)));
    let signed = row(&keys, &file, (&list, Known::default()));
    assert_eq!((standing(&signed), &signed.signature), (&Standing::New, &Signature::Fits(BySignature::Withdrawn)));
    assert_eq!(signed.withdrawn.as_ref().map(|withdrawn| withdrawn.what.reason.as_str()), Some(REASON));

    allowed(&mut list, &file);
    let clicked = row(&keys, &file, (&list, Known::default()));
    assert_eq!(standing(&clicked), &Standing::New, "the person is asked again");
    assert!(clicked.is_barred() && !clicked.is_in_use(Work::Export));
    assert_eq!(clicked.listed, Some(Standing::Allowed(GRANTS)), "what they answered is not taken away silently");
    assert!(clicked.is_as_in(&Agreed::of(list.clone())), "so their new answer holds for this row");
}

#[test]
fn a_click_after_the_person_read_of_it_counts_until_they_forget_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Export]));
    put(&file, &signature(&keys.release, &text(&file)));
    let mut list = AllowList::default();
    allowed(&mut list, &file);
    let withdrawn = WithdrawnList::parse(&naming(&file, 1)).expect("a list");
    let what = withdrawn.of(&file.hash).expect("named");
    let mut known = Known::default();
    known.allow(&file.hash, what);
    let by_hand = row(&keys, &file, (&list, known.clone()));
    assert_eq!(standing(&by_hand), &Standing::Allowed(GRANTS), "what they gave it, not all it asks for");
    assert_eq!(by_hand.signature, Signature::Fits(BySignature::Withdrawn), "as a module that nobody signed");
    assert!(!by_hand.is_barred() && by_hand.is_in_use(Work::Export) && by_hand.withdrawn.is_some());

    let anew = naming(&file, 2).replace(SINCE, "2027-01-01");
    let anew = WithdrawnList::parse(&anew).expect("a list");
    assert!(!known.is_allowed(&file.hash, anew.of(&file.hash).expect("named")), "withdrawn anew it asks anew");

    let forgotten = row(&keys, &file, (&AllowList::default(), known.clone()));
    assert!(forgotten.is_barred(), "nothing is allowed without an entry");
    known.keep_listed(&list.to_text());
    assert!(known.is_allowed(&file.hash, what));
    known.keep_listed("");
    assert!(!known.is_allowed(&file.hash, what) && known.is_told(&file.hash, what));
}

#[test]
fn a_note_of_what_the_person_knows_that_does_not_read_whole_counts_as_none() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = file(root.path(), "a program", &shape(MODULE, &[Work::Step]));
    let list = WithdrawnList::parse(&naming(&file, 1)).expect("a list");
    let mut known = Known::default();
    known.allow(&file.hash, list.of(&file.hash).expect("named"));
    let text = known.to_text();
    assert_eq!(text, format!("allowed  {0}  {SINCE}\ntold  {0}  {SINCE}\n", file.hash));
    assert_eq!(Known::parse(&text), known);
    for other in [
        text.trim_end(),
        &format!("{text}more\n"),
        &text.replace("told", "tell"),
        &text.replace(SINCE, "soon"),
    ] {
        assert_eq!(Known::parse(other), Known::default(), "{other:?}");
    }
}

#[test]
fn a_withdrawn_reader_does_not_offer_itself_for_a_file() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let keys = Keys::new();
    let file = file(root.path(), "made", &shape(MODULE, &[Work::Read]));
    let row = row(&keys, &file, (&AllowList::default(), Known::default()));
    assert!(waiting_readers(&found(&file.program), &row).is_none());
}
