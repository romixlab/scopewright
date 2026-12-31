//! The list of allowed programs, which older versions of Scopewright read and write too: what they wrote holds as they
//! meant it, and what they do to a newer list never widens it.

use super::made::{GRANTS, allowed, file, shape};
use crate::Work;
use crate::agreed::{Agreed, agree};
use eventfull_module_api::{DeviceKind, DeviceOwned, PermissionKindOwned, PermissionOwned};
use eventfull_module_host::{AllowList, Grant, Grants, ModuleFile, PersonsAct, Standing};

const MODULE: &str = "org.example.made";

/// What a list of `text` says, all of whose entries read.
fn parse(text: &str) -> AllowList {
    let kept = AllowList::parse(text).expect("a list");
    assert_eq!(kept.void, [], "no entry is lost: {text}");
    kept.list
}

/// The list as an older version finds it: it reads the same text and knows nothing of contracts.
fn older(list: &AllowList) -> AllowList {
    parse(&list.to_text())
}

/// For which works `file` is allowed by `list`.
fn works(list: &AllowList, file: &ModuleFile) -> Vec<Work> {
    let agreed = Agreed::of(list.clone());
    let is_allowed = |work: &Work| matches!(agreed.standing(file, *work), Standing::Allowed(_));
    Work::ALL.into_iter().filter(is_allowed).collect()
}

/// A list with `file` allowed for all it could do.
fn allowed_for_all(file: &ModuleFile) -> AllowList {
    let mut list = AllowList::default();
    allowed(&mut list, file);
    agree(&mut list, file, &Work::ALL).expect("the list takes it");
    list
}

/// The text is written by hand, as versions up to 0.37 write it: this must read for as long as such a file may lie on a disk.
#[test]
fn what_was_allowed_before_is_allowed_for_exports_alone_with_the_same_grants() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let mut says = shape(MODULE, &Work::ALL);
    let ask = |kind| PermissionOwned { kind, required: false, reason: "It is faster.".to_owned() };
    says.needs.permissions = vec![ask(PermissionKindOwned::Gpu), ask(PermissionKindOwned::Network)];
    let file = file(root.path(), "a program", &says);
    let text = format!("{}  {MODULE}\n  gpu refused\n  network granted\n  unprotected granted\n", file.hash);

    let agreed = Agreed::of(parse(&text));
    let grants = Grants { network: true, ..GRANTS };
    assert_eq!(agreed.standing(&file, Work::Export), Standing::Allowed(grants));
    for work in [Work::Read, Work::Step] {
        assert!(!agreed.is_asked(&file, work), "{work:?}");
        assert_eq!(agreed.standing(&file, work), Standing::New, "{work:?}");
    }
    assert_eq!(agreed.list().to_text(), text, "and it is kept as it was");
}

#[test]
fn the_person_agrees_to_what_they_were_asked_about_alone() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = file(root.path(), "a program", &shape(MODULE, &Work::ALL));
    for asked in [
        &[Work::Export][..],
        &[Work::Export, Work::Step],
        &[Work::Export, Work::Read],
        &Work::ALL,
    ] {
        let mut list = AllowList::default();
        allowed(&mut list, &file);
        agree(&mut list, &file, asked).expect("the list takes it");
        assert_eq!(works(&older(&list), &file), asked);
    }
}

#[test]
fn an_older_version_reads_a_newer_list_and_finds_no_more_in_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = file(root.path(), "a program", &shape(MODULE, &Work::ALL));
    let list = older(&allowed_for_all(&file));
    assert_eq!(list.standing(&file), Standing::Allowed(GRANTS));
}

#[test]
fn a_permission_an_older_version_takes_back_leaves_the_rest() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let mut says = shape(MODULE, &Work::ALL);
    let network = PermissionKindOwned::Network;
    says.needs.permissions = vec![PermissionOwned {
        kind: network,
        required: false,
        reason: "It asks a server.".to_owned(),
    }];
    let file = file(root.path(), "a program", &says);
    let mut list = AllowList::default();
    let grants = Grants { network: true, ..GRANTS };
    list.allow(PersonsAct::by_the_person(), &file, grants).expect("it needs nothing");
    agree(&mut list, &file, &Work::ALL).expect("the list takes it");

    let mut list = older(&list);
    list.take_back(MODULE, &Grant::Network);
    let agreed = Agreed::of(older(&list));
    for work in Work::ALL {
        assert_eq!(agreed.standing(&file, work), Standing::Allowed(GRANTS), "{work:?}");
    }
}

#[test]
fn what_an_older_version_forgets_or_allows_again_is_asked_about_anew() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = file(root.path(), "a program", &shape(MODULE, &Work::ALL));

    let mut forgotten = older(&allowed_for_all(&file));
    forgotten.forget(MODULE);
    assert_eq!(works(&older(&forgotten), &file), []);
    allowed(&mut forgotten, &file);
    assert_eq!(works(&older(&forgotten), &file), [Work::Export]);

    let mut again = older(&allowed_for_all(&file));
    allowed(&mut again, &file);
    assert_eq!(works(&older(&again), &file), [Work::Export]);
}

#[test]
fn an_agreement_is_for_these_very_files_and_touches_no_other_entry() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let says = shape(MODULE, &Work::ALL);
    let (first, second) = (file(root.path(), "a program", &says), file(root.path(), "another one", &says));
    let other = file(root.path(), "a program", &shape("org.example.other", &Work::ALL));
    let mut list = AllowList::default();
    for file in [&first, &second, &other] {
        allowed(&mut list, file);
    }
    agree(&mut list, &other, &[Work::Export, Work::Read]).expect("the list takes it");
    agree(&mut list, &second, &[Work::Export, Work::Step]).expect("the list takes it");
    let list = older(&list);
    assert_eq!(works(&list, &first), [Work::Export]);
    assert_eq!(works(&list, &second), [Work::Export, Work::Step]);
    assert_eq!(works(&list, &other), [Work::Export, Work::Read]);
    let changed = file(root.path(), "a third one", &says);
    assert_eq!(works(&list, &changed), [], "nothing is carried over to other files");
}

/// Each entry is an agreement to exports, for older versions too: so none is made without the question about them.
#[test]
fn a_program_is_not_allowed_without_the_question_about_its_exports() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let both = file(root.path(), "a program", &shape(MODULE, &[Work::Export, Work::Step]));
    let mut list = AllowList::default();
    allowed(&mut list, &both);
    agree(&mut list, &both, &[Work::Step]).expect_err("its exports would be allowed with it");

    let steps = file(root.path(), "another one", &shape("org.example.other", &[Work::Step]));
    allowed(&mut list, &steps);
    agree(&mut list, &steps, &[Work::Step]).expect("it writes none");
}

/// The list notes a device each program asked for. One that asks for the device whose id stands for a contract has that
/// line without a question about the contract.
#[test]
fn a_program_makes_no_agreement_by_what_it_asks_for() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let mut says = shape(MODULE, &Work::ALL);
    let device = |id: &str| {
        let kind = DeviceKind::Usb(id.parse().expect("an id"));
        let kind = PermissionKindOwned::Device(DeviceOwned { kind, label: "A radio".to_owned() });
        PermissionOwned { kind, required: false, reason: "It listens.".to_owned() }
    };
    says.needs.permissions = vec![device("ffff:0001"), device("ffff:0002")];
    let file = file(root.path(), "a program", &says);
    let mut list = AllowList::default();
    allowed(&mut list, &file);
    let text = list.to_text();
    assert!(
        text.contains("  usb ffff:0001 refused\n  usb ffff:0002 refused\n"),
        "it wrote the lines of an agreement: {text}"
    );
    assert_eq!(works(&list, &file), [Work::Export]);
    let refused = agree(&mut list, &file, &[Work::Export, Work::Read]);
    assert!(refused.is_err(), "nor can such a program be agreed to: {refused:?}");
    assert_eq!(list.to_text(), text, "and the list stays as it was");
}
