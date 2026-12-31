//! The page of a program that Scopewright withdrew (DATA-23): it says why and since when, and only a click after that allows it.
//! The list comes as an update check brings it. The keys are made for one test and thrown away.

use super::signed::{SIGNED, keys, pair, sign, signature_over};
use super::{NETWORK, accept_the_unprotected, click, install, is_disabled, page, page_with, standing, until};
use crate::settled::TestSession;
use egui_kittest::kittest::Queryable as _;
use eventfull_module_host::Standing;
use minisign::KeyPair;
use scopewright::export_modules::take_attached;
use std::path::Path;
use sw_export_programs::withdraw;
use ve_release::manifest::Attached;

const REASON: &str = "It writes past the end of a table.";
/// What the page says while a program is not started for that.
const BARRED: &str = "Not started";

/// The first list, which names `program`.
fn naming(program: &Path) -> String {
    withdraw(None, &[program.to_owned()], ("2026-12-31", REASON)).expect("a list")
}

/// Gives the app what the manifest of a release has: `list`, signed by `key`.
fn check_for_updates(session: &TestSession, list: &str, key: &KeyPair) {
    let mut attached = Attached::default();
    attached.put("withdrawn-modules", list).expect("a text for the app");
    let signature = signature_over(list, key);
    attached.put("withdrawn-modules.minisig", &signature).expect("a text for the app");
    take_attached(session.commands().module_programs(), &attached);
}

#[test]
fn a_withdrawn_program_is_named_with_the_reason_and_allowed_only_by_a_click_after_that() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let release = pair();
    let program = install(root.path());
    sign(&program, &release);
    let (mut h, session) = page_with(root.path(), Some(keys(&release)));
    h.get_by_label("Allowed");
    h.get_by_label("List of withdrawn programs: none yet.");

    check_for_updates(&session, &naming(&program), &release);
    until(&mut h, "it is withdrawn", |h| h.query_by_label(BARRED).is_some());
    // told once that is written to the disk, which is after the page shows it
    until(&mut h, "the person is told", |h| h.query_by_label_contains("no longer starts").is_some());
    assert_eq!(standing(&session), Standing::New);
    h.get_by_label("Withdrawn");
    h.get_by_label(&format!("Scopewright withdrew version 1.2.0 on 2026-12-31: {REASON}"));
    h.get_by_label_contains("List of withdrawn programs: number 1, last refreshed ");
    h.get_by_label(SIGNED);
    assert!(is_disabled(&h, "Turn on"), "its signature allows nothing any more");

    click(&mut h, "Allow…");
    h.get_by_label_contains("Allow it only when you know that this does not matter to you.");
    click(&mut h, NETWORK);
    accept_the_unprotected(&mut h);
    click(&mut h, "Allow");
    until(&mut h, "it is allowed", |h| h.query_by_label("Allowed").is_some());
    assert!(matches!(standing(&session), Standing::Allowed(_)));
    h.get_by_label("Withdrawn");
    h.get_by_label_contains("You allowed it all the same");
}

#[test]
fn a_list_that_is_not_signed_by_scopewright_changes_nothing_and_is_named() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let release = pair();
    let program = install(root.path());
    sign(&program, &release);
    let (mut h, session) = page_with(root.path(), Some(keys(&release)));
    check_for_updates(&session, &naming(&program), &pair());
    until(&mut h, "the page says so", |h| {
        h.query_by_label_contains("that the update check brought does not count").is_some()
    });
    h.get_by_label("Allowed");
    assert!(h.query_by_label("Withdrawn").is_none());
}

#[test]
fn a_channel_that_sends_no_list_changes_nothing() {
    let root = tempfile::tempdir().expect("a scratch folder");
    install(root.path());
    let (_h, session) = page(root.path());
    take_attached(session.commands().module_programs(), &Attached::default());
    let state = session.commands().module_programs().programs().withdrawn;
    assert_eq!(state, sw_export_programs::WithdrawnState::default());
}
