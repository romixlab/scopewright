//! The Settings window's page of export programs (FILE-15): it lists them, starts none, and only a click on the
//! question's button allows one, with what the person switched on.

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_export_module::api::{FilePlanOwned, FormatInfoOwned, Preview, RequestOwned, ShapeKind, Takes, VerdictOwned};
use eventfull_export_module::{Files, Format, Module, Result as Answered, Writer, failed};
use eventfull_module_api::{NeedsOwned, PermissionKindOwned, PermissionOwned};
use eventfull_module_host::{Grants, Relay, Standing, closes_files};
use std::path::{Path, PathBuf};
use wire_weaver::shrink_wrap::SerializeShrinkWrapOwned as _;

/// The id of the program in the tests.
const MODULE: &str = "tech.vhrd.test-tones";
/// The switches of what it asks for.
const NETWORK: &str = "Use the network";
const GPU: &str = "Compute on the graphics processor";

/// A format that is only listed.
struct Tones;

impl Format for Tones {
    fn info(&self) -> FormatInfoOwned {
        FormatInfoOwned {
            id: "tones".into(),
            label: "Tones".into(),
            about: "Never written.".into(),
            extensions: vec!["tones".into()],
            media_type: "text/plain".into(),
            takes: vec![Takes { shape: ShapeKind::Table, tracks_max: 1 }],
            preview: Preview::Text,
            settings: vec![],
        }
    }

    fn check(&self, _request: &RequestOwned) -> Answered<VerdictOwned> {
        let file = FilePlanOwned { suffix: String::new(), extension: "tones".into() };
        Ok(VerdictOwned { losses: vec![], files: vec![file], about: vec![] })
    }

    fn begin(&self, _request: RequestOwned, _files: Files) -> Answered<Box<dyn Writer>> {
        Err(failed("it is only listed"))
    }
}

/// The shape file of a program that can't work without the network and would like the graphics processor.
fn shape() -> Vec<u8> {
    let asks = |kind, required, reason: &str| PermissionOwned { kind, required, reason: reason.to_owned() };
    let permissions = vec![
        asks(PermissionKindOwned::Network, true, "Sends the tones to a server."),
        asks(PermissionKindOwned::Gpu, false, "Computes faster."),
    ];
    let module = Module::new(MODULE, "Test tones", "1.2.0", "MIT")
        .needs(NeedsOwned { threads: None, permissions })
        .format(Tones);
    module.shape().expect("it describes itself").to_ww_bytes_owned().expect("it has a wire form")
}

/// Puts the program into the person's folder under `root`. Its file is no program: to start it would fail.
fn install(root: &Path) -> PathBuf {
    let folder = root.join("modules").join("tones");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let program = folder.join(format!("export_tones{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&program, "no program").expect("written");
    let mut shape_file = program.clone().into_os_string();
    shape_file.push(".shape");
    std::fs::write(shape_file, shape()).expect("written");
    program
}

/// The app on `root` with its Settings window open at the page, and its session.
fn page(root: &Path) -> (Harness<'static, Settled>, TestSession) {
    let limits = sw_commands::Limits::default();
    let session = TestSession::on_files("roman", [1; 16], root.to_owned(), limits).expect("an untitled project");
    let relay = Relay {
        program: env!("CARGO_BIN_EXE_scopewright").into(),
        command: scopewright::export_modules::RELAY.into(),
    };
    session.commands().use_export_programs(relay);
    let mut h = app_on(session.clone());
    // tall enough for the whole question
    h.set_size(egui::vec2(1100.0, 1600.0));
    h.state_mut().app_mut().show_page(scopewright::pages::Page::Captures);
    h.state_mut().app_mut().open_settings("export_programs");
    until(&mut h, "the page is read", |h| {
        h.query_by_label("Look again").is_some_and(|button| !button.accesskit_node().is_disabled())
    });
    (h, session)
}

/// How the one program stands.
fn standing(session: &TestSession) -> Standing {
    let shown = session.commands().export_modules().programs();
    let [row] = &*shown.programs else {
        panic!("one program: {:?}", shown.programs)
    };
    row.module.as_ref().expect("its files read").1.clone()
}

/// Clicks what is labelled `label`, and lets the page show what came of it. It scrolls there first: how long the
/// question is depends on what the system leaves open.
fn click(h: &mut Harness<'static, Settled>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(4);
    h.get_by_label(label).click();
    h.run_steps(4);
}

fn is_disabled(h: &Harness<'static, Settled>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Accepts what this system can't keep the program from, where it asks for that.
fn accept_the_unprotected(h: &mut Harness<'static, Settled>) {
    if !closes_files() {
        assert!(is_disabled(h, "Allow"), "not before the person accepts it");
        click(h, "I accept that this version can do whatever I can");
    }
}

#[test]
fn a_page_without_programs_says_so() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (h, _session) = page(root.path());
    h.get_by_label("No export programs are installed.");
}

#[test]
fn the_person_allows_a_program_what_they_switched_on() {
    let root = tempfile::tempdir().expect("a scratch folder");
    install(root.path());
    let (mut h, session) = page(root.path());
    h.get_by_label("Test tones");
    h.get_by_label("New, not started");
    assert_eq!(standing(&session), Standing::New);

    click(&mut h, "Allow…");
    h.get_by_label_contains("Sends the tones to a server.");
    assert!(is_disabled(&h, "Allow"), "the network is needed and off");
    click(&mut h, NETWORK);
    accept_the_unprotected(&mut h);
    assert_eq!(standing(&session), Standing::New, "a switch alone allows nothing");
    click(&mut h, "Allow");
    until(&mut h, "it is allowed", |h| h.query_by_label("Allowed").is_some());
    let allowed = Grants { network: true, unprotected: !closes_files(), ..Grants::default() };
    assert_eq!(standing(&session), Standing::Allowed(allowed), "no graphics processor: it stayed off");
    assert!(h.query_by_label(GPU).is_none(), "the page names only what it has");
}

#[test]
fn a_cancel_allows_nothing() {
    let root = tempfile::tempdir().expect("a scratch folder");
    install(root.path());
    let (mut h, session) = page(root.path());
    click(&mut h, "Allow…");
    click(&mut h, NETWORK);
    click(&mut h, "Cancel");
    assert_eq!(standing(&session), Standing::New);
    click(&mut h, "Allow…");
    assert!(is_disabled(&h, "Allow"), "a question asked again starts with everything off");
}

#[test]
fn other_files_ask_again() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let program = install(root.path());
    let (mut h, session) = page(root.path());
    click(&mut h, "Allow…");
    click(&mut h, NETWORK);
    accept_the_unprotected(&mut h);
    click(&mut h, "Allow");
    until(&mut h, "it is allowed", |h| h.query_by_label("Allowed").is_some());

    std::fs::write(&program, "another one").expect("written");
    click(&mut h, "Look again");
    until(&mut h, "it is new again", |h| h.query_by_label("Changed, not started").is_some());
    assert!(matches!(standing(&session), Standing::Changed { .. }));
    click(&mut h, "Allow…");
    h.get_by_label_contains("another program that took the id");
    assert!(is_disabled(&h, "Allow"), "nothing is carried over");
}

#[test]
fn a_program_that_lost_what_it_needs_is_not_started() {
    let root = tempfile::tempdir().expect("a scratch folder");
    install(root.path());
    let (mut h, session) = page(root.path());
    click(&mut h, "Allow…");
    click(&mut h, NETWORK);
    accept_the_unprotected(&mut h);
    click(&mut h, "Allow");
    until(&mut h, "it is allowed", |h| h.query_by_label("Allowed").is_some());

    // the network's is the first; a system without protection has another
    h.get_all_by_label("Take back").next().expect("a button for the network").click();
    until(&mut h, "it is not started any more", |h| h.query_by_label("Not started").is_some());
    assert!(matches!(standing(&session), Standing::Lacking { .. }));
    click(&mut h, "Forget");
    until(&mut h, "it is new", |h| h.query_by_label("New, not started").is_some());
}

/// The files with Rust code of `folder` and all in it, without those of tests.
fn sources(folder: &Path, into: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("a folder of the repository") {
        let path = entry.expect("readable").path();
        if path.is_dir() {
            if path.file_name().is_none_or(|name| name != "tests" && name != "target") {
                sources(&path, into);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            into.push(path);
        }
    }
}

/// The act that allows a program is made in one place, the question's button: a second one could be reached by what is
/// no person.
#[test]
fn the_persons_act_is_made_by_the_button_alone() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    sources(&crates, &mut files);
    let mut made = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a source file is text");
        for line in text.lines().filter(|line| line.contains("by_the_person")) {
            made.push((file.clone(), line.trim().to_owned()));
        }
    }
    let [(file, line)] = made.as_slice() else {
        panic!("one place: {made:#?}")
    };
    assert!(file.ends_with("scopewright/src/export_modules/page.rs"), "{}", file.display());
    assert_eq!(line, "commands.export_modules().allow(PersonsAct::by_the_person(), file, grants);");
}
