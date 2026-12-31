//! Programs signed by Scopewright (DATA-23): one starts without a question and without an entry in the list, until its signature
//! is gone or the person turns it off, in every Scopewright at once. The keys are made for one test and thrown away.

use super::{ExportsApart, NO_LIMIT, PROGRAM, ended, install, row, spectrum, start};
use crate::{Bench, WALL_ZERO};
use eventfull_module_host::{PersonsAct, Relay, Standing};
use minisign::{KeyAlgorithm, KeyPair};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_commands::{Commands, Limits};
use sw_export_programs::{BySignature, ModuleKeys, Signature, module_text};
use sw_exports_api::ExportWhatOwned;
use sw_session_api::JobStateOwned;
use sw_settings::ExportsSettings;

pub(super) fn pair() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).expect("a throwaway key pair")
}

fn signature_file(program: &Path) -> PathBuf {
    let mut file = program.as_os_str().to_owned();
    file.push(".minisig");
    file.into()
}

/// Signs `program` by `key`, for this system.
fn sign(program: &Path, key: &KeyPair) {
    let target = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let text = module_text(program, &target).expect("its files read");
    std::fs::write(signature_file(program), signature_over(&text, key)).expect("written");
}

/// The signature of `text` by `key`, as `minisign -S` writes it.
pub(super) fn signature_over(text: &str, key: &KeyPair) -> String {
    let made = minisign::sign(Some(&key.pk), &key.sk, text.as_bytes(), Some("timestamp:0\tfile:made"), None);
    made.expect("a signature").into_string()
}

/// Starts the use of programs on `bench`, as a build with `keys` does.
fn uses(bench: &Bench, keys: &ModuleKeys) {
    bench
        .commands
        .use_export_settings(&ExportsSettings { answer_max: NO_LIMIT, ..ExportsSettings::default() });
    bench.commands.trust_module_keys(keys.clone());
    bench.commands.use_export_programs(Relay { program: PROGRAM.into(), command: "relay".into() });
}

/// A bench whose one program is signed, with where it lies, the key that signed it, and the keys of the build.
pub(super) fn signed() -> (Bench, PathBuf, KeyPair, ModuleKeys) {
    let bench = Bench::on_files_on(Arc::new(ExportsApart(tokio::runtime::Handle::current())));
    let program = install(&bench, "bad", PROGRAM);
    let release = pair();
    sign(&program, &release);
    let keys = ModuleKeys::of(&release.pk.to_base64(), &pair().pk.to_base64()).expect("two public keys");
    uses(&bench, &keys);
    (bench, program, release, keys)
}

/// Another Scopewright of the person on the folder of `bench`.
pub(super) fn another(bench: &Bench, keys: &ModuleKeys) -> Bench {
    let folders = sw_paths::Folders::under(bench.root.path().to_owned());
    let tasks = Arc::new(ExportsApart(tokio::runtime::Handle::current()));
    let other = Bench::made_on(tempfile::tempdir().expect("a scratch folder"), WALL_ZERO, |actors, clock, _root| {
        Commands::on_files(actors, clock, tasks, folders, [9; 16], Limits::default()).expect("an untitled project")
    });
    uses(&other, keys);
    other
}

/// How the export by the program ends on `bench`; `None` where it does not begin. Each goes into an empty folder of its own: a
/// file that is there and was not agreed to stops one too, whatever the program may do.
pub(super) async fn exported(bench: &Bench, what: &ExportWhatOwned) -> Option<JobStateOwned> {
    let empty = tempfile::tempdir_in(bench.root.path()).expect("a scratch folder").keep();
    let job = start(bench, what, "honest", &empty).await.ok()?;
    Some(ended(bench, job).await)
}

fn standing(bench: &Bench) -> Standing {
    row(bench).module.expect("its files read").1
}

#[tokio::test]
async fn a_signed_program_exports_without_a_question_and_the_list_is_not_written() {
    let (bench, ..) = signed();
    assert!(row(&bench).is_by_signature());
    let what = spectrum(&bench).await;
    assert_eq!(exported(&bench, &what).await, Some(JobStateOwned::Done));
    let list = bench.root.path().join("export_modules/allowed.txt");
    assert!(!list.exists(), "older versions, which know no signatures, find nothing that they would start");
}

#[tokio::test]
async fn a_signature_that_is_gone_starts_nothing_more() {
    let (bench, program, ..) = signed();
    let what = spectrum(&bench).await;
    assert_eq!(exported(&bench, &what).await, Some(JobStateOwned::Done));
    std::fs::remove_file(signature_file(&program)).expect("there");
    // nobody looked at the folder since
    assert_ne!(exported(&bench, &what).await, Some(JobStateOwned::Done));
    bench.commands.module_programs().look_again();
    assert_eq!((standing(&bench), row(&bench).signature), (Standing::New, Signature::None));
}

#[tokio::test]
async fn what_is_turned_off_is_off_in_every_scopewright_and_for_a_newer_version() {
    let (bench, program, release, keys) = signed();
    let other = another(&bench, &keys);
    assert!(row(&other).is_by_signature());
    let what = spectrum(&other).await;
    assert_eq!(exported(&other, &what).await, Some(JobStateOwned::Done));

    let module = row(&bench).module.expect("its files read").0.shape.module;
    bench.commands.module_programs().turn_off(module.clone());
    assert_eq!((standing(&bench), row(&bench).signature), (Standing::New, Signature::Fits(BySignature::Off)));
    assert_ne!(exported(&other, &what).await, Some(JobStateOwned::Done), "the other one did not look since");

    let mut bytes = std::fs::read(&program).expect("the program");
    bytes.push(0);
    std::fs::write(&program, bytes).expect("a newer version");
    sign(&program, &release);
    for bench in [&bench, &other] {
        bench.commands.module_programs().look_again();
        assert_eq!((standing(bench), row(bench).signature), (Standing::New, Signature::Fits(BySignature::Off)));
    }

    other.commands.module_programs().turn_on(PersonsAct::by_the_person(), module);
    assert!(row(&other).is_by_signature());
    bench.commands.module_programs().look_again();
    assert!(row(&bench).is_by_signature());
}

#[tokio::test]
async fn the_person_is_told_of_a_signed_program_once() {
    let (bench, program, release, keys) = signed();
    let news = bench.commands.module_programs().take_news();
    let [line] = news.as_slice() else { panic!("one line: {news:?}") };
    assert!(line.contains("signed by Scopewright") && line.contains("Bad export"), "{line}");
    let mut bytes = std::fs::read(&program).expect("the program");
    bytes.push(0);
    std::fs::write(&program, bytes).expect("a newer version");
    sign(&program, &release);
    bench.commands.module_programs().look_again();
    assert!(row(&bench).is_by_signature());
    let other = another(&bench, &keys);
    for bench in [&bench, &other] {
        assert_eq!(bench.commands.module_programs().take_news(), Vec::<String>::new());
    }
}

/// An unreadable note of what the person turned off must not turn anything on.
#[tokio::test]
async fn a_note_of_what_is_turned_off_that_does_not_read_allows_nothing() {
    let (bench, ..) = signed();
    let what = spectrum(&bench).await;
    std::fs::write(bench.root.path().join("export_modules/signed.txt"), "off").expect("written");
    assert_ne!(exported(&bench, &what).await, Some(JobStateOwned::Done));
    bench.commands.module_programs().look_again();
    let shown = bench.commands.module_programs().programs();
    assert!(shown.notice.as_ref().is_some_and(|why| why.contains("signed.txt")), "{:?}", shown.notice);
    assert_eq!(shown.programs[0].signature, Signature::Fits(BySignature::Unread));
}
