//! The page of a program signed by Scopewright (DATA-23): it is allowed without a click, says so, and is turned off and on
//! there. The keys are made for one test and thrown away.

use super::{MODULE, click, install, install_with, is_disabled, page, page_with, shape_of_all, standing, until};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_module_host::{Grants, Standing, closes_files};
use minisign::{KeyAlgorithm, KeyPair};
use std::path::{Path, PathBuf};
use sw_export_programs::{ModuleKeys, module_text};

pub(super) const SIGNED: &str = "Signed by Scopewright";

pub(super) fn pair() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).expect("a throwaway key pair")
}

/// The keys of a build whose release key is `release`.
pub(super) fn keys(release: &KeyPair) -> ModuleKeys {
    ModuleKeys::of(&release.pk.to_base64(), &pair().pk.to_base64()).expect("two public keys")
}

/// Signs `program` by `key`, for this system.
pub(super) fn sign(program: &Path, key: &KeyPair) {
    let target = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let text = module_text(program, &target).expect("its files read");
    let mut file = program.as_os_str().to_owned();
    file.push(".minisig");
    std::fs::write(PathBuf::from(file), signature_over(&text, key)).expect("written");
}

/// The signature of `text` by `key`, as `minisign -S` writes it.
pub(super) fn signature_over(text: &str, key: &KeyPair) -> String {
    let made = minisign::sign(Some(&key.pk), &key.sk, text.as_bytes(), Some("timestamp:0\tfile:made"), None);
    made.expect("a signature").into_string()
}

/// All that the program asks for, and what this system can't keep it from.
fn all() -> Standing {
    Standing::Allowed(Grants {
        network: true,
        gpu: true,
        unprotected: !closes_files(),
        ..Grants::default()
    })
}

#[test]
fn a_signed_program_is_allowed_without_a_click_and_turned_off_and_on() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let release = pair();
    sign(&install_with(root.path(), &shape_of_all()), &release);
    let (mut h, session) = page_with(root.path(), Some(keys(&release)));
    assert_eq!(standing(&session), all());
    h.get_by_label(SIGNED);
    h.get_by_label("Allowed");
    h.get_by_label_contains("is signed by Scopewright and now in use");
    let is_open = h.query_by_label_contains("This system cannot keep it out of your files").is_some();
    assert_eq!(is_open, !closes_files(), "the page says where nothing protects");
    assert!(is_disabled(&h, "Change…") && is_disabled(&h, "Forget"), "its signature answers for all of it");
    let is_off = h.get_all_by_label("Take back").all(|button| button.accesskit_node().is_disabled());
    assert!(is_off, "and no part of it is taken back");

    click(&mut h, "Turn off");
    until(&mut h, "it is off", |h| h.query_by_label("New, not started").is_some());
    assert_eq!(standing(&session), Standing::New);
    h.get_by_label(SIGNED);
    h.get_by_label_contains("You turned it off");
    assert!(!is_disabled(&h, "Allow…"), "the person may answer as for any other");

    click(&mut h, "Turn on");
    until(&mut h, "it is on", |h| h.query_by_label("Allowed").is_some());
    assert_eq!(standing(&session), all());
}

#[test]
fn the_question_about_a_signed_program_says_who_made_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let release = pair();
    sign(&install(root.path()), &release);
    let (mut h, _session) = page_with(root.path(), Some(keys(&release)));
    click(&mut h, "Turn off");
    until(&mut h, "it is off", |h| h.query_by_label("New, not started").is_some());
    click(&mut h, "Allow…");
    h.get_by_label(&format!("Allow {MODULE}?"));
    h.get_by_label_contains("these very files come from who makes Scopewright");
}

#[test]
fn a_signature_that_does_not_fit_is_named_and_the_person_is_asked() {
    let root = tempfile::tempdir().expect("a scratch folder");
    sign(&install(root.path()), &pair());
    let (mut h, session) = page_with(root.path(), Some(keys(&pair())));
    assert_eq!(standing(&session), Standing::New);
    h.get_by_label("Signature does not count");
    h.get_by_label_contains("a key that is not Scopewright's");
    assert!(h.query_by_label(SIGNED).is_none() && h.query_by_label("Turn on").is_none());
    click(&mut h, "Allow…");
    h.get_by_label_contains("Scopewright can't tell who made this program");
}

#[test]
fn a_build_without_keys_asks_about_a_signed_program() {
    let root = tempfile::tempdir().expect("a scratch folder");
    sign(&install(root.path()), &pair());
    let (h, session) = page(root.path());
    assert_eq!(standing(&session), Standing::New);
    h.get_by_label_contains("has no key to check it with");
}
