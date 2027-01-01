//! The Settings window's page of module programs (DATA-14, FILE-15): it lists them, starts none, and only a click on the
//! question's button allows one, with what the person switched on.

mod on_path;
mod signed;
mod withdrawn;

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_export_module::api::{FilePlanOwned, FormatInfoOwned, Preview, RequestOwned, ShapeKind, Takes, VerdictOwned};
use eventfull_export_module::{Files, Format, Module, Result as Answered, Writer, failed};
use eventfull_module_api::{DeviceKind, DeviceOwned, NeedsOwned, PermissionKindOwned, PermissionOwned, ShapeOwned};
use eventfull_module_host::{Grants, Relay, Standing, closes_files, read_module};
use eventfull_reader_module::Reader;
use eventfull_reader_module::api::{FileHeadOwned, ReaderInfoOwned, RequestOwned as ReadRequest, RestOwned, Sure};
use eventfull_step_module::api::{FindingsOwned, InputInfoOwned, PlanOwned, RequestOwned as StepRequest, RoleNeeded, StepInfoOwned};
use eventfull_step_module::{Result as Worked, Step, Work, failed as not_worked, need};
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

/// A step that is only listed.
struct Quieter;

impl Step for Quieter {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "quieter".into(),
            label: "Quieter".into(),
            about: "Never run.".into(),
            menu: "Test".into(),
            settings: vec![],
            inputs: vec![InputInfoOwned {
                label: "Curve".into(),
                tables_min: 1,
                tables_max: 1,
                needs: vec![need("Level", RoleNeeded::Measured)],
            }],
            drawn: vec![],
        }
    }

    fn check(&self, _request: &StepRequest) -> Worked<PlanOwned> {
        Err(not_worked("it is only listed"))
    }

    fn run(&self, _request: StepRequest, _desk: eventfull_step_module::Desk) -> Work<Worked<FindingsOwned>> {
        Box::pin(async { Err(not_worked("it is only listed")) })
    }
}

/// A reader that is only listed.
struct Recorded;

impl Reader for Recorded {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: "recorded".into(),
            label: "Recorded tones".into(),
            about: "Never read.".into(),
            extensions: vec!["tones".into()],
            signatures: vec![],
            settings: vec![],
        }
    }

    fn recognise(&self, _file: &FileHeadOwned) -> Option<(Sure, String)> {
        None
    }

    fn read(&self, _request: ReadRequest, _desk: eventfull_reader_module::Desk) -> Work<Worked<RestOwned>> {
        Box::pin(async { Err(not_worked("it is only listed")) })
    }
}

/// What the shape file says of a program that can't work without the network and would like the graphics processor.
fn shape() -> ShapeOwned {
    let asks = |kind, required, reason: &str| PermissionOwned { kind, required, reason: reason.to_owned() };
    let permissions = vec![
        asks(PermissionKindOwned::Network, true, "Sends the tones to a server."),
        asks(PermissionKindOwned::Gpu, false, "Computes faster."),
    ];
    let module = Module::new(MODULE, "Test tones", "1.2.0", "MIT")
        .needs(NeedsOwned { threads: None, permissions })
        .format(Tones);
    module.shape().expect("it describes itself")
}

/// The same program, which reads files and works on tables too.
fn shape_of_all() -> ShapeOwned {
    let mut shape = shape();
    let steps = eventfull_step_module::Module::new(MODULE, "Test tones", "1.2.0", "MIT").step(Quieter);
    let readers = eventfull_reader_module::Module::new(MODULE, "Test tones", "1.2.0", "MIT").reader(Recorded);
    shape.serves.extend(steps.shape().expect("it describes itself").serves);
    shape.serves.extend(readers.shape().expect("it describes itself").serves);
    shape
}

/// Puts the program into the person's folder under `root`. Its file is no program: to start it would fail.
fn install(root: &Path) -> PathBuf {
    install_with(root, &shape())
}

/// [install] with a shape file that says `shape`.
fn install_with(root: &Path, shape: &ShapeOwned) -> PathBuf {
    let folder = root.join("modules").join("tones");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let program = folder.join(format!("export_tones{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&program, "no program").expect("written");
    let mut shape_file = program.clone().into_os_string();
    shape_file.push(".shape");
    std::fs::write(shape_file, shape.to_ww_bytes_owned().expect("it has a wire form")).expect("written");
    program
}

/// The app on `root` with its Settings window open at the page, and its session.
fn page(root: &Path) -> (Harness<'static, Settled>, TestSession) {
    page_with(root, None)
}

/// [page] of a build with `keys`.
fn page_with(root: &Path, keys: Option<sw_export_programs::ModuleKeys>) -> (Harness<'static, Settled>, TestSession) {
    let limits = sw_commands::Limits::default();
    let session = TestSession::on_files("roman", [1; 16], root.to_owned(), limits).expect("an untitled project");
    let relay = Relay {
        program: env!("CARGO_BIN_EXE_scopewright").into(),
        command: scopewright::export_modules::RELAY.into(),
    };
    if let Some(keys) = keys {
        session.commands().trust_module_keys(keys);
    }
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
    let shown = session.commands().module_programs().programs();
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
    h.get_by_label("No module programs are installed.");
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
fn other_versions_that_stay_allowed_are_shown_and_taken_back() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let program = install(root.path());
    let older = std::fs::read(&program).expect("it was written");
    let (mut h, session) = page(root.path());
    let allow = |h: &mut Harness<'static, Settled>| {
        click(h, "Allow…");
        click(h, NETWORK);
        accept_the_unprotected(h);
        click(h, "Allow");
        until(h, "it is allowed", |h| h.query_by_label("Allowed").is_some());
    };
    allow(&mut h);
    assert!(h.query_by_label("Forget the others").is_none(), "there are none");
    std::fs::write(&program, "a newer one").expect("written");
    click(&mut h, "Look again");
    until(&mut h, "it is new again", |h| h.query_by_label("Changed, not started").is_some());
    allow(&mut h);
    h.get_by_label("1 other version is allowed too");
    let before = standing(&session);

    click(&mut h, "Forget the others");
    until(&mut h, "no other is left", |h| h.query_by_label("1 other version is allowed too").is_none());
    assert_eq!(standing(&session), before, "what this one may stays");
    std::fs::write(&program, older).expect("written");
    click(&mut h, "Look again");
    until(&mut h, "the older one asks again", |h| h.query_by_label("Changed, not started").is_some());
    assert!(matches!(standing(&session), Standing::Changed { .. }));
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

/// What the program is used for, by name.
fn used_for(session: &TestSession) -> Vec<String> {
    let shown = session.commands().module_programs().programs();
    let row = shown.programs.first().expect("the program");
    let works = row.works.iter().map(|work| work.work).filter(|work| row.is_in_use(*work));
    works.map(|work| format!("{work:?}")).collect()
}

#[test]
fn the_question_says_all_a_program_does_and_whose_words_it_shows() {
    let root = tempfile::tempdir().expect("a scratch folder");
    install_with(root.path(), &shape_of_all());
    let (mut h, session) = page(root.path());
    for does in ["Writes export formats", "Reads files", "Works on tables"] {
        h.get_by_label(does);
    }
    click(&mut h, "Allow…");
    h.get_by_label(&format!("Allow {MODULE}?"));
    h.get_by_label("It calls itself “Test tones”, version 1.2.0, and lies in your Scopewright folder.");
    h.get_by_label_contains("are the program's own words");
    h.get_by_label("The program says: “Sends the tones to a server.”");
    for does in ["• Writes export formats", "• Reads files", "• Works on tables"] {
        h.get_by_label_contains(does);
    }
    click(&mut h, NETWORK);
    accept_the_unprotected(&mut h);
    click(&mut h, "Allow");
    until(&mut h, "it is allowed", |h| h.query_by_label("Allowed").is_some());
    assert_eq!(used_for(&session), ["Export", "Read", "Step"], "one click for all the question named");
}

/// An older Scopewright allowed these very files, and asked about exports alone.
#[test]
fn a_program_allowed_before_is_asked_about_what_it_does_beside_exports() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let program = install_with(root.path(), &shape_of_all());
    let file = read_module(&program).expect("its files read");
    let list = format!("{}  {MODULE}\n  network granted\n  gpu refused\n  unprotected granted\n", file.hash);
    let own = root.path().join("export_modules");
    std::fs::create_dir_all(&own).expect("a scratch folder");
    std::fs::write(own.join("allowed.txt"), list).expect("written");

    let (mut h, session) = page(root.path());
    h.get_by_label("Allowed");
    assert_eq!(h.get_all_by_label("New, not used").count(), 2, "files and tables");
    assert_eq!(used_for(&session), ["Export"], "what was allowed goes on without a question");
    let before = standing(&session);

    click(&mut h, "Allow…");
    assert!(!is_disabled(&h, "Allow"), "what it had is switched on");
    click(&mut h, "Cancel");
    assert_eq!(used_for(&session), ["Export"], "a question alone allows nothing");
    click(&mut h, "Allow…");
    click(&mut h, "Allow");
    until(&mut h, "it is asked about all", |h| h.query_all_by_label("New, not used").next().is_none());
    assert_eq!(used_for(&session), ["Export", "Read", "Step"]);
    assert_eq!(standing(&session), before, "with the same grants");
}

/// The list of what is allowed can't leave exports out, so the question names them also where they are of no use now.
#[test]
fn the_question_names_what_can_not_be_used_now() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let mut shape = shape_of_all();
    // the first is that of exports: its formats no longer read
    shape.serves[0].about.clear();
    install_with(root.path(), &shape);
    let (mut h, session) = page(root.path());
    h.get_by_label("Not usable for this");
    click(&mut h, "Allow…");
    h.get_by_label_contains("• Writes export formats");
    h.get_by_label("Not usable now");
    click(&mut h, NETWORK);
    accept_the_unprotected(&mut h);
    click(&mut h, "Allow");
    until(&mut h, "it is allowed", |h| h.query_by_label("Allowed").is_some());
    assert_eq!(used_for(&session), ["Read", "Step"]);
}

#[test]
fn a_program_whose_id_begins_like_one_of_the_app_is_told_apart() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let shape = ShapeOwned {
        module: "tech.vhrd.scopewright-readers.tones".into(),
        ..shape_of_all()
    };
    install_with(root.path(), &shape);
    let (mut h, _session) = page(root.path());
    click(&mut h, "Allow…");
    h.get_by_label_contains("That says nothing of who made it.");
}

/// The page was that of export programs alone: its old words still find it.
#[test]
fn the_search_finds_the_page_by_old_and_new_words() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _session) = page(root.path());
    for word in ["export programs", "plugin", "network", "module programs", "reader", "table"] {
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
        h.run_steps(4);
        let focused = h.get_all_by_role(Role::TextInput).find(|field| field.is_focused());
        focused.expect("the search has the focus").type_text(word);
        h.run_steps(4);
        assert!(h.query_by_label("Look again").is_some(), "{word}");
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
    }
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
/// no person. The one that lets a signature count again is made by its button in the same file (DATA-23).
///
/// A yes to one call of a module that is allowed already is another thing: it is made where the gate's leave for that very call is
/// taken, once it is a person's (DATA-26). It allows no program.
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
    let (calls, acts): (Vec<_>, Vec<_>) = made.iter().partition(|(file, _)| file.ends_with("sw_data_commands/src/calls/run.rs"));
    let calls: Vec<&str> = calls.iter().map(|(_, line)| line.as_str()).collect();
    assert_eq!(calls, ["Ok(ready.agreed(PersonsYes::by_the_person()))"], "the yes to one call, and no act");
    for (file, _) in &acts {
        assert!(file.ends_with("scopewright/src/export_modules/page.rs"), "{}", file.display());
    }
    let lines: Vec<&str> = acts.iter().map(|(_, line)| line.as_str()).collect();
    let expected = [
        "commands.module_programs().allow(PersonsAct::by_the_person(), row, grants);",
        "commands.module_programs().turn_on(PersonsAct::by_the_person(), module);",
    ];
    assert_eq!(lines, expected, "one place each");
}

/// The list and the folders are reached from the page alone. A command, a script or a setting that did would be another way
/// in, for whoever calls it. The start of the app and the update check reach them too, each for one call that can only stop a
/// program: it hands in a list of withdrawn ones, which counts when Scopewright signed it (DATA-23).
#[test]
fn the_list_of_programs_is_reached_from_the_page_alone() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    sources(&crates, &mut files);
    let mut beside = Vec::new();
    let mut is_on_page = false;
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a source file is text");
        let is_page = file.ends_with("scopewright/src/export_modules/page.rs");
        for line in text.lines().filter(|line| line.contains(".module_programs()")) {
            is_on_page |= is_page;
            if !is_page {
                assert!(file.ends_with("scopewright/src/export_modules.rs"), "{}: {line}", file.display());
                beside.push(line.trim().to_owned());
            }
        }
    }
    assert!(is_on_page, "the page reaches them");
    let expected = [
        "commands.module_programs().carry_withdrawn(sw_export_programs::WithdrawnTexts { list, signature });",
        "let programs = std::sync::Arc::downgrade(commands.module_programs());",
    ];
    assert_eq!(beside, expected, "a third one is another way in");

    let taking = std::fs::read_to_string(crates.join("product/scopewright/src/export_modules.rs")).expect("a source file is text");
    let calls: Vec<&str> = taking.lines().map(str::trim).filter(|line| line.starts_with("programs.")).collect();
    assert_eq!(calls, ["programs.refresh_withdrawn(texts);"], "all that the update check does with them");
}

/// Has the person allow the program with the network, by clicks.
fn allow_with_network(h: &mut Harness<'static, Settled>) {
    click(h, "Allow…");
    click(h, NETWORK);
    accept_the_unprotected(h);
    click(h, "Allow");
    until(h, "it is allowed", |h| h.query_by_label("Allowed").is_some());
}

/// The question began with what the program had then: an answer to it would give back what was taken since.
#[test]
fn a_question_goes_once_the_program_stands_otherwise() {
    let root = tempfile::tempdir().expect("a scratch folder");
    install(root.path());
    let (mut h, session) = page(root.path());
    allow_with_network(&mut h);
    click(&mut h, "Change…");
    assert!(h.query_by_label("Allow").is_some(), "the person is asked");
    h.get_all_by_label("Take back").next().expect("a button for the network").click();
    until(&mut h, "it is not started any more", |h| h.query_by_label("Not started").is_some());
    assert!(h.query_by_label("Allow").is_none(), "the old question is gone");
    assert!(matches!(standing(&session), Standing::Lacking { .. }));
}

/// Another Scopewright of the person took the network back while the question was open here, and no look came since.
#[test]
fn an_answer_gives_back_nothing_another_app_took() {
    let root = tempfile::tempdir().expect("a scratch folder");
    install(root.path());
    let (mut h, session) = page(root.path());
    allow_with_network(&mut h);
    click(&mut h, "Change…");
    let list = root.path().join("export_modules/allowed.txt");
    let before = std::fs::read_to_string(&list).expect("the list");
    let taken = before.replace("network granted", "network refused");
    assert_ne!(taken, before);
    std::fs::write(&list, &taken).expect("written by the other app");

    click(&mut h, "Allow");
    let why = "is no longer what it was when you were asked";
    until(&mut h, "the person is told", |h| h.query_by_label_contains(why).is_some());
    assert_eq!(std::fs::read_to_string(&list).expect("the list"), taken, "nothing is written");
    assert!(matches!(standing(&session), Standing::Lacking { .. }));
    h.get_by_label("Not started");
    click(&mut h, "Allow…");
    assert!(is_disabled(&h, "Allow"), "asked anew, the network is off");
}

#[test]
fn the_question_marks_what_no_allowed_version_did() {
    let root = tempfile::tempdir().expect("a scratch folder");
    install(root.path());
    let (mut h, _session) = page(root.path());
    allow_with_network(&mut h);
    install_with(root.path(), &shape_of_all());
    click(&mut h, "Look again");
    until(&mut h, "it is new again", |h| h.query_by_label("Changed, not started").is_some());
    click(&mut h, "Allow…");
    assert_eq!(
        h.get_all_by_label("New").count(),
        2,
        "files and tables; it wrote formats and asked for the same before"
    );
}

#[test]
fn the_page_says_what_the_list_still_allows_and_forgets_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let mut shape = shape_of_all();
    // the first is that of exports: its formats no longer read
    shape.serves[0].about.clear();
    let file = read_module(&install_with(root.path(), &shape)).expect("its files read");
    let list = format!("{}  {MODULE}\n  network granted\n  gpu refused\n  unprotected granted\n", file.hash);
    let own = root.path().join("export_modules");
    std::fs::create_dir_all(&own).expect("a scratch folder");
    std::fs::write(own.join("allowed.txt"), list).expect("written");

    let (mut h, _session) = page(root.path());
    let still = "The list still allows its exports";
    h.get_by_label("New, not started");
    h.get_by_label_contains(still);
    assert!(!is_disabled(&h, "Forget"));
    click(&mut h, "Forget");
    until(&mut h, "the list has nothing of it", |h| h.query_by_label_contains(still).is_none());
    assert!(is_disabled(&h, "Forget"));
    let kept = std::fs::read_to_string(own.join("allowed.txt")).expect("the list");
    assert!(!kept.contains(MODULE), "{kept}");
}

#[test]
fn the_page_says_why_a_program_that_needs_a_device_can_not_be_allowed() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let mut shape = shape_of_all();
    let device = DeviceOwned { kind: DeviceKind::Serial, label: "A meter".into() };
    shape.needs.permissions.push(PermissionOwned {
        kind: PermissionKindOwned::Device(device),
        required: true,
        reason: "Reads the meter.".into(),
    });
    install_with(root.path(), &shape);
    let (h, _session) = page(root.path());
    h.get_by_label("Not usable");
    h.get_by_label_contains("It asks for a device of this PC");
    assert!(is_disabled(&h, "Allow…"));
}

/// The notice comes once the wait for the other Scopewright ends, and stays through a look the person did not ask for.
#[test]
fn a_notice_of_a_change_stays_until_the_next_click() {
    let root = tempfile::tempdir().expect("a scratch folder");
    install(root.path());
    let (mut h, session) = page(root.path());
    allow_with_network(&mut h);
    let lock = std::fs::File::options().write(true).open(root.path().join("export_modules/allowed.lock"));
    let lock = lock.expect("made by the first change");
    lock.try_lock().expect("free");
    h.get_all_by_label("Take back").next().expect("a button for the network").click();
    until(&mut h, "the notice", |h| h.query_by_label_contains("Taken back, but").is_some());
    drop(lock);

    session.commands().module_programs().look_again();
    until(&mut h, "the look ends", |_| !session.commands().module_programs().programs().is_looking);
    h.run_steps(4);
    h.get_by_label_contains("Taken back, but");
    click(&mut h, "Look again");
    until(&mut h, "it was read", |h| h.query_by_label_contains("Taken back, but").is_none());
}

/// Scopewright answers for its own commands alone, and the page says no more than that.
#[test]
fn the_page_says_who_can_change_the_list() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (h, _session) = page(root.path());
    h.get_by_label_contains("No command of Scopewright changes this list");
    h.get_by_label_contains("A program that runs as you, such as an agent with a terminal, can change");
}
