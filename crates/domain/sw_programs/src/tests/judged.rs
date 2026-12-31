//! What the programs found may be used for, by what they say of themselves and what the person allowed.

use super::made::{allowed, found, group, shape};
use crate::agreed::{Agreed, agree};
use crate::held::waiting_readers;
use crate::judge::{One, Own, Place, ProgramRow, rows};
use crate::{APP, Work};
use eventfull_module_api::{DeviceKind, DeviceOwned, PermissionKindOwned, PermissionOwned};
use eventfull_module_host::{self as host, AllowList, Found, Standing, read_module};
use sw_modules::InUse;

const MODULE: &str = "org.example.made";

/// The rows of `ones` with `list`, where the exports' side refuses none.
fn judged(ones: &[One], list: &AllowList) -> Vec<ProgramRow> {
    judged_with(ones, list, &[])
}

/// [judged], with why the exports' side refuses each.
fn judged_with(ones: &[One], list: &AllowList, exports: &[Option<String>]) -> Vec<ProgramRow> {
    rows(ones, &Agreed::of(list.clone()), &Own::of(&InUse::own()), exports)
}

/// Adds the program `one` to `list`, allowed for `works`.
fn allow(list: &mut AllowList, one: &One, works: &[Work]) {
    let file = one.file.as_ref().expect("its files read");
    allowed(list, file);
    agree(list, file, works).expect("the list takes it");
}

fn is_allowed(row: &ProgramRow) -> bool {
    matches!(row.module, Ok((_, Standing::Allowed(_))))
}

#[test]
fn a_program_is_used_for_what_the_person_was_asked_about_alone() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let one = [found(root.path(), "one", &shape(MODULE, &Work::ALL))];
    let mut list = AllowList::default();
    let [row] = judged(&one, &list).try_into().expect("one row");
    assert_eq!(
        (row.usable(), row.not_asked()),
        (Work::ALL.to_vec(), vec![Work::Read, Work::Step, Work::Pipeline, Work::Call])
    );
    assert!(row.waits() && row.waits_with_pipelines());
    assert!(Work::ALL.into_iter().all(|work| !row.is_in_use(work)), "a new one is not used");

    allow(&mut list, &one[0], &[Work::Export]);
    let [row] = judged(&one, &list).try_into().expect("one row");
    assert!(is_allowed(&row), "what was allowed stays allowed");
    assert!(row.is_in_use(Work::Export) && !row.is_in_use(Work::Read) && !row.is_in_use(Work::Step));
    assert!(row.waits(), "the person is asked about the rest");

    allow(&mut list, &one[0], &Work::ALL);
    let [row] = judged(&one, &list).try_into().expect("one row");
    assert!(Work::ALL.into_iter().all(|work| row.is_in_use(work)));
    assert!(!row.waits() && row.not_asked().is_empty());
}

#[test]
fn a_program_of_steps_that_was_never_asked_about_is_new_whatever_the_list_says() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let one = [found(root.path(), "one", &shape(MODULE, &[Work::Step]))];
    let mut list = AllowList::default();
    allow(&mut list, &one[0], &[]);
    let [row] = judged(&one, &list).try_into().expect("one row");
    assert_eq!(row.module.expect("its files read").1, Standing::New);
}

#[test]
fn formats_that_do_not_read_leave_the_rest_of_a_program() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let why = [Some("its formats are not read".to_owned())];
    let both = [found(root.path(), "both", &shape(MODULE, &[Work::Export, Work::Step]))];
    let mut list = AllowList::default();
    let [row] = judged_with(&both, &list, &why).try_into().expect("one row");
    assert_eq!((row.usable(), row.refusal), (vec![Work::Step], None));
    allow(&mut list, &both[0], &[Work::Export]);
    let [row] = judged_with(&both, &list, &why).try_into().expect("one row");
    assert!(!is_allowed(&row), "what it was allowed for does not work, so it is new");

    let formats = [found(root.path(), "formats", &shape(MODULE, &[Work::Export]))];
    let [row] = judged_with(&formats, &list, &why).try_into().expect("one row");
    assert_eq!((row.usable(), row.refusal.as_ref()), (vec![], why[0].as_ref()));
}

#[test]
fn no_program_takes_a_name_of_the_app() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let own = InUse::own();
    let (steps, readers) = (own.steps[0].id.clone(), own.readers[0].id.clone());
    for id in [APP, "tech.vhrd.scopewright.more", "tech.vhrd", &steps, &readers] {
        let one = [found(root.path(), id, &shape(id, &[Work::Step]))];
        let [row] = judged(&one, &AllowList::default()).try_into().expect("one row");
        assert!(row.refusal.is_some_and(|why| why.contains("Scopewright's own")), "{id}");
    }
    for setting in [
        format!("{APP}.text"),
        steps.clone(),
        format!("{steps}.baseline"),
        format!("{readers}.any"),
    ] {
        let mut says = shape(MODULE, &[Work::Step]);
        says.groups.push(group(&setting));
        let one = [found(root.path(), &setting, &says)];
        let [row] = judged(&one, &AllowList::default()).try_into().expect("one row");
        assert!(row.refusal.is_some_and(|why| why.contains("Scopewright's own")), "{setting}");
    }
}

/// A reader of the app that also comes as a program continues the id of the app's readers. Anybody can do that.
#[test]
fn a_program_whose_id_continues_that_of_the_apps_readers_is_marked() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let id = format!("{}.made", InUse::own().readers[0].id);
    let mut says = shape(&id, &[Work::Read]);
    says.groups.push(group(&id));
    says.groups.push(group("eventfull.shared"));
    let ones = [
        found(root.path(), "like", &says),
        found(root.path(), "other", &shape(MODULE, &[Work::Read])),
    ];
    let [like, other] = judged(&ones, &AllowList::default()).try_into().expect("two rows");
    assert_eq!((like.refusal, other.refusal), (None, None));
    assert!(like.is_like_own && !other.is_like_own);
}

#[test]
fn of_two_programs_with_one_id_the_first_allowed_one_is_used() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let ones = [
        found(root.path(), "a", &shape(MODULE, &[Work::Export])),
        found(root.path(), "b", &shape(MODULE, &[Work::Step])),
    ];
    let mut list = AllowList::default();
    let [first, second] = judged(&ones, &list).try_into().expect("two rows");
    assert_eq!((first.refusal, second.refusal), (None, None), "a new one stands in nobody's way");
    allow(&mut list, &ones[1], &[Work::Step]);
    let [_, second] = judged(&ones, &list).try_into().expect("two rows");
    assert!(second.is_in_use(Work::Step));
    allow(&mut list, &ones[0], &[Work::Export]);
    let [first, second] = judged(&ones, &list).try_into().expect("two rows");
    assert!(first.is_in_use(Work::Export) && !second.is_in_use(Work::Step), "whatever their contracts");
    assert!(second.refusal.is_some_and(|why| why.contains("same id")));
}

#[test]
fn a_setting_of_another_allowed_program_is_not_taken() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let mut says = shape("org.example.taker", &[Work::Step]);
    says.groups.push(group("org.example.made.look"));
    let ones = [
        found(root.path(), "a", &shape(MODULE, &[Work::Export])),
        found(root.path(), "b", &says),
    ];
    let mut list = AllowList::default();
    allow(&mut list, &ones[1], &[Work::Step]);
    let [_, taker] = judged(&ones, &list).try_into().expect("two rows");
    assert!(taker.is_in_use(Work::Step), "nobody else has it");
    allow(&mut list, &ones[0], &[Work::Export]);
    let [owner, taker] = judged(&ones, &list).try_into().expect("two rows");
    assert!(owner.is_in_use(Work::Export) && !taker.is_in_use(Work::Step));
    assert!(taker.refusal.is_some_and(|why| why.contains("another program you allowed")));
}

#[test]
fn a_program_of_no_known_contract_or_without_a_shape_is_listed_with_the_reason() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let mut says = shape(MODULE, &[Work::Step]);
    says.serves[0].contract.crate_id = "another_contract".into();
    let program = root.path().join("bare");
    std::fs::write(&program, "a program").expect("written");
    let module = read_module(&program);
    let ones = [
        found(root.path(), "one", &says),
        One::from(Found { program, place: host::Place::App, module }),
    ];
    let [unknown, bare] = judged(&ones, &AllowList::default()).try_into().expect("two rows");
    assert!(unknown.works.is_empty() && unknown.refusal.is_some_and(|why| why.contains("nothing this version")));
    assert!(bare.module.is_err() && bare.works.is_empty() && !bare.waits());
    assert_eq!((bare.program.as_str(), bare.place), ("bare", Place::App));
}

/// The list has no word for "not the exports": what it says is kept apart from what the program is used for here.
#[test]
fn a_program_that_is_new_here_may_still_be_allowed_for_exports_by_the_list() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let why = [Some("its formats are not read".to_owned())];
    let one = [found(root.path(), "both", &shape(MODULE, &[Work::Export, Work::Step]))];
    let mut list = AllowList::default();
    let [row] = judged_with(&one, &list, &why).try_into().expect("one row");
    assert!(!row.is_listed_for_exports() && !row.is_known(), "a new one is nowhere in the list");

    allow(&mut list, &one[0], &[Work::Export]);
    let [row] = judged_with(&one, &list, &why).try_into().expect("one row");
    assert!(!is_allowed(&row));
    assert!(matches!(row.listed, Some(Standing::Allowed(_))), "{:?}", row.listed);
    assert!(row.is_listed_for_exports() && row.is_known(), "so it can be forgotten");

    allow(&mut list, &one[0], &[Work::Export, Work::Step]);
    let [row] = judged_with(&one, &list, &why).try_into().expect("one row");
    assert!(is_allowed(&row) && !row.is_listed_for_exports(), "nothing is left to say");
}

#[test]
fn what_no_allowed_version_did_is_new() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let new = |row: &ProgramRow| -> Vec<Work> { row.works.iter().filter(|work| work.is_new).map(|work| work.work).collect() };
    let first = found(root.path(), "first", &shape(MODULE, &[Work::Export, Work::Read]));
    let next = [found(root.path(), "next", &shape(MODULE, &Work::ALL))];
    let mut list = AllowList::default();
    let [row] = judged(&next, &list).try_into().expect("one row");
    assert_eq!(new(&row), [], "nothing was allowed, so nothing stands out");

    allow(&mut list, &first, &[Work::Export, Work::Read]);
    let [row] = judged(&next, &list).try_into().expect("one row");
    assert!(matches!(row.listed, Some(Standing::Changed { .. })), "{:?}", row.listed);
    assert_eq!(new(&row), [Work::Step, Work::Pipeline, Work::Call]);

    allow(&mut list, &next[0], &[Work::Export]);
    let [row] = judged(&next, &list).try_into().expect("one row");
    assert_eq!(
        new(&row),
        [Work::Read, Work::Step, Work::Pipeline, Work::Call],
        "of these very files the person was asked about exports alone"
    );
}

#[test]
fn a_program_that_asks_for_a_device_is_refused_in_plain_words() {
    let root = tempfile::tempdir().expect("a scratch folder");
    for works in [&[Work::Export][..], &[Work::Read, Work::Step]] {
        let mut says = shape(MODULE, works);
        let device = DeviceOwned { kind: DeviceKind::Serial, label: "A meter".to_owned() };
        says.needs.permissions = vec![PermissionOwned {
            kind: PermissionKindOwned::Device(device),
            required: true,
            reason: "It reads the meter.".to_owned(),
        }];
        let one = [found(root.path(), &format!("{works:?}"), &says)];
        let [row] = judged(&one, &AllowList::default()).try_into().expect("one row");
        assert_eq!(row.usable(), []);
        assert!(row.refusal.is_some_and(|why| why.contains("asks for a device of this PC")), "{works:?}");
    }
}

/// The same grants may stand for less work: an older version that allows the program again asks about exports alone.
#[test]
fn a_row_is_as_in_the_list_until_the_list_says_something_else_of_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let first = found(root.path(), "first", &shape(MODULE, &[Work::Export, Work::Read]));
    let next = [found(root.path(), "next", &shape(MODULE, &Work::ALL))];
    let list = |allowed: &[(&One, &[Work])]| {
        let mut list = AllowList::default();
        for (one, works) in allowed {
            allow(&mut list, one, works);
        }
        list
    };
    let lists = [
        list(&[]),
        list(&[(&next[0], &Work::ALL)]),
        list(&[(&next[0], &[Work::Export])]),
        list(&[(&first, &[Work::Export])]),
        list(&[(&first, &[Work::Export, Work::Read])]),
    ];
    for (at, shown) in lists.iter().enumerate() {
        let [row] = judged(&next, shown).try_into().expect("one row");
        for (now, list) in lists.iter().enumerate() {
            assert_eq!(row.is_as_in(&Agreed::of(list.clone())), at == now, "shown {at}, now {now}");
        }
    }
}

#[test]
fn a_program_of_pipelines_says_what_it_reads_and_waits_apart_from_steps() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let one = [found(root.path(), "one", &shape(MODULE, &[Work::Pipeline]))];
    let mut list = AllowList::default();
    let [row] = judged(&one, &list).try_into().expect("one row");
    assert!(row.waits_with_pipelines() && !row.waits(), "no step and no reader waits");
    let [work] = row.works.try_into().expect("one work");
    assert_eq!(work.takes, ["“Level” reads Input (samples) and gives Level"]);

    allow(&mut list, &one[0], &[Work::Pipeline]);
    let [row] = judged(&one, &list).try_into().expect("one row");
    assert!(row.is_in_use(Work::Pipeline) && !row.waits_with_pipelines());
}

#[test]
fn the_readers_of_a_program_wait_until_it_is_allowed_to_read() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let one = [found(root.path(), "one", &shape(MODULE, &[Work::Export, Work::Read]))];
    let mut list = AllowList::default();
    let [row] = judged(&one, &list).try_into().expect("one row");
    let waiting = waiting_readers(&one[0], &row).expect("a new one waits");
    assert_eq!((waiting.id.as_str(), waiting.label.as_str(), waiting.version.as_str()), (MODULE, "Made", "1.0.0"));
    let readers: Vec<_> = waiting.offers.iter().map(|reader| reader.id.as_str()).collect();
    assert_eq!(readers, ["counts"], "its files say so, it never ran");

    allow(&mut list, &one[0], &[Work::Export]);
    let [row] = judged(&one, &list).try_into().expect("one row");
    assert!(waiting_readers(&one[0], &row).is_some(), "the person was not asked about reading");

    allow(&mut list, &one[0], &[Work::Export, Work::Read]);
    let [row] = judged(&one, &list).try_into().expect("one row");
    assert!(waiting_readers(&one[0], &row).is_none(), "now it is in use");

    let steps = found(root.path(), "steps", &shape("org.example.steps", &[Work::Step]));
    let [row] = judged(core::slice::from_ref(&steps), &AllowList::default()).try_into().expect("one row");
    assert!(row.waits() && waiting_readers(&steps, &row).is_none(), "it reads no file");
}
