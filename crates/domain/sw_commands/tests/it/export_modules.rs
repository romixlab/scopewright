//! Export programs (FILE-15): nothing starts before the person allows it, a bad program ends its own export only, and no
//! agent or script allows, adds or reaches one.
//!
//! The programs are real processes, so these tests run in real time. None decides by it: each waits for a state.

use crate::project::{at, reach};
use crate::sound::{clip, path};
use crate::{AGENT, Bench};
use eventfull_module_host::{Grants, PersonsAct, Relay, Standing, closes_files};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Connection, Joining, Tile, Trust};
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, Face, TapeRun};
use sw_commands::{ExportProgramRow, HeldTasks, Tasks};
use sw_layouts_api::Layouts as _;
use sw_session_api::{
    ExportModuleState, ExportWhatOwned, Exports as _, JobId, JobStateOwned, Jobs as _, Project as _, Session as _, SessionError,
    SpectrumExportOwned, SpectrumWindow, Tapes as _,
};
use sw_settings::ExportsSettings;
use wire_weaver::call::{BoxFuture, CallError};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Secs};

/// The program with the bad formats, and the relay of the tests.
const PROGRAM: &str = env!("CARGO_BIN_EXE_sw_bad_export");
/// The id of its module.
const MODULE: &str = "tech.vhrd.bad-export";
/// The name of the work that writes an export.
const EXPORT_TASK: &str = "sw-export";
/// The name of the work that looks for programs and changes what is allowed.
const PROGRAMS_TASK: &str = "sw-export-programs";
/// As good as never: a test that waits this long has failed.
const NEVER: Duration = Duration::from_secs(60);
/// Longer than [NEVER]: a program that ends within it was not ended by the limit of an answer.
const NO_LIMIT: Secs<u32> = Secs::new(3600);
/// Time between two looks at a state.
const LOOK_EVERY: Duration = Duration::from_millis(5);
/// The name of a saved layout.
const LAYOUT: &str = "mine";
/// The connection of a script.
const SCRIPT: Connection = Connection(2);
/// The connection of an agent that runs on another PC.
const FAR: Connection = Connection(3);

/// Runs an export on a thread of its own, as the app does, so a test can cancel it; everything else at once.
struct ExportsApart(tokio::runtime::Handle);

impl Tasks for ExportsApart {
    fn spawn(&self, _name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        self.0.spawn(work);
        Ok(())
    }

    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        if name == EXPORT_TASK {
            self.0.spawn_blocking(work);
        } else {
            work();
        }
        Ok(())
    }
}

/// A bench with the program in the person's folder, looked for and not allowed; and a spectrum to export.
async fn installed() -> (Bench, ExportWhatOwned) {
    let bench = installed_on(Arc::new(ExportsApart(tokio::runtime::Handle::current())));
    let what = spectrum(&bench).await;
    (bench, what)
}

/// A bench on `tasks` with the program in the person's folder, and the look for it asked for.
fn installed_on(tasks: Arc<dyn Tasks>) -> Bench {
    let bench = Bench::on_files_on(tasks);
    let folder = module_folder(&bench);
    std::fs::create_dir_all(&folder).expect("a folder of the scratch folder");
    let program = folder.join(format!("export_bad{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(PROGRAM, &program).expect("the program installed");
    let shaped = std::process::Command::new(&program).arg("--shape").status().expect("it runs");
    assert!(shaped.success(), "the program writes its shape file");
    bench
        .commands
        .use_export_settings(&ExportsSettings { answer_max: NO_LIMIT, ..ExportsSettings::default() });
    bench.commands.use_export_programs(Relay { program: PROGRAM.into(), command: "relay".into() });
    bench
}

/// [installed], and allowed by the person, also where this system protects nothing.
async fn allowed() -> (Bench, ExportWhatOwned) {
    let (bench, what) = installed().await;
    let (file, _) = row(&bench).module.expect("it reads");
    let grants = Grants { unprotected: true, ..Grants::default() };
    bench.commands.allow_export_program(PersonsAct::by_the_person(), file, grants);
    let (_, standing) = row(&bench).module.expect("it reads");
    assert!(matches!(standing, Standing::Allowed(_)), "{standing:?}");
    (bench, what)
}

/// The folder of the program's module.
fn module_folder(bench: &Bench) -> PathBuf {
    bench.root.path().join("modules").join("bad")
}

/// The one program found.
fn row(bench: &Bench) -> ExportProgramRow {
    let shown = bench.commands.export_programs();
    assert_eq!(shown.notice, None);
    let [row] = &*shown.programs else {
        panic!("one program: {:?}", shown.programs)
    };
    row.clone()
}

/// The spectrum of all of a sound clip.
async fn spectrum(bench: &Bench) -> ExportWhatOwned {
    let file = bench.root.path().join("ice.wav");
    clip(&file);
    let TapeRun { run, .. } = crate::files::sound(bench, file.to_str().expect("text"), None).await;
    let described = bench.commands.captures().store().described(run).expect("described");
    let def = described.tracks.values().find(|def| def.label == sw_sound::LABEL).expect("a sound track");
    let track = sw_capture::eventfull_store::describe::track_def_id(def);
    ExportWhatOwned::Spectrum(SpectrumExportOwned {
        track: sw_api_types::TrackRef { run, track },
        span: None,
        fft: Count::new(256),
        window: SpectrumWindow::Hann,
        channels: MaxLen::new(Vec::new()).expect("none"),
    })
}

/// The person's export of `what` as `format` of the program into `folder`, begun.
async fn start(bench: &Bench, what: &ExportWhatOwned, format: &str, folder: &Path) -> Result<JobId, CallError<SessionError>> {
    std::fs::create_dir_all(folder).expect("a scratch folder");
    let to = path(folder.join("tones").to_str().expect("text"));
    let format = MaxLen::new(format!("{MODULE}/{format}")).expect("a short id");
    let none = MaxLen::new(String::new()).expect("none");
    bench
        .served
        .session()
        .exports()
        .start(&Bench::person(), what.clone(), format, none, to, false)
        .await
}

/// How `job` ended.
async fn ended(bench: &Bench, job: JobId) -> JobStateOwned {
    let begun = Instant::now();
    while begun.elapsed() < NEVER {
        let info = bench.served.session().jobs().one(&Bench::person(), job).await.expect("listed");
        if info.state != JobStateOwned::Running {
            return info.state;
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
    panic!("the export still runs after {NEVER:?}");
}

/// The names of the files in `folder`, also the hidden ones: a part of a file is one.
fn files(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).expect("a folder");
    entries.map(|entry| entry.expect("readable").file_name().to_string_lossy().into_owned()).collect()
}

/// Why the export as `format` failed. No file may be left of it, and the next export must work.
async fn fails(format: &str, answer_max: Secs<u32>) -> String {
    let (bench, what) = allowed().await;
    bench.commands.use_export_settings(&ExportsSettings { answer_max, ..ExportsSettings::default() });
    let folder = bench.root.path().join("out");
    let job = start(&bench, &what, format, &folder).await.expect("begun");
    let JobStateOwned::Failed { error } = ended(&bench, job).await else {
        panic!("{format} did not fail")
    };
    assert!(error.starts_with("Bad export: "), "it names the program: {}", error.as_str());
    assert_eq!(files(&folder), Vec::<String>::new(), "{format} left something");
    bench
        .commands
        .use_export_settings(&ExportsSettings { answer_max: NO_LIMIT, ..ExportsSettings::default() });
    let job = start(&bench, &what, "honest", &folder).await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done, "the export after {format}");
    error.to_string()
}

#[tokio::test]
async fn an_allowed_program_writes_the_file() {
    let (bench, what) = allowed().await;
    let folder = bench.root.path().join("out");
    let job = start(&bench, &what, "honest", &folder).await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    assert_eq!(files(&folder), ["tones.txt"]);
    let written = std::fs::read_to_string(folder.join("tones.txt")).expect("text");
    assert!(written.starts_with("a block\n"), "{written}");
}

#[tokio::test]
async fn a_program_that_never_answers_ends_at_the_limit() {
    let why = fails("stuck", Secs::new(1)).await;
    assert!(why.contains("within 1000 ms"), "{why}");
}

#[tokio::test]
async fn a_program_that_crashes_is_told_with_its_last_words() {
    let why = fails("crash", NO_LIMIT).await;
    assert!(why.contains("the last word of the crash"), "{why}");
}

#[tokio::test]
async fn a_program_that_floods_is_ended() {
    fails("flood", NO_LIMIT).await;
}

#[tokio::test]
async fn a_program_that_lies_about_a_length_is_ended() {
    fails("lies", NO_LIMIT).await;
}

#[tokio::test]
async fn a_program_writes_no_file_by_itself() {
    if !closes_files() {
        println!("skipped: this system does not keep a program out of the person's files");
        return;
    }
    let why = fails("writes", NO_LIMIT).await;
    assert!(why.contains("no file beside the program: PermissionDenied"), "{why}");
}

#[tokio::test]
async fn a_cancel_ends_a_program_that_never_answers() {
    let (bench, what) = allowed().await;
    let folder = bench.root.path().join("out");
    let job = start(&bench, &what, "stuck", &folder).await.expect("begun");
    bench.served.session().jobs().cancel(&Bench::person(), job).await.expect("asked to stop");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Cancelled);
    assert_eq!(files(&folder), Vec::<String>::new());
}

#[tokio::test]
async fn a_program_is_listed_and_not_started_before_it_is_allowed() {
    let (bench, what) = installed().await;
    let session = bench.served.session();
    let listed = session.exports().modules(&Bench::agent()).await.expect("an agent reads the list");
    let module = listed.iter().find(|module| module.id.as_str() == MODULE).expect("listed");
    assert_eq!(module.state, ExportModuleState::New);
    assert!(module.why.is_some(), "why it is not usable");
    assert_eq!(module.formats.len(), 6, "what it would write");
    let formats = session.exports().formats(&Bench::person()).await.expect("the formats");
    assert!(formats.iter().all(|format| !format.id.starts_with(MODULE)), "none of it is offered");
    let refused = start(&bench, &what, "honest", &bench.root.path().join("out")).await;
    assert!(refused.is_err(), "{refused:?}");
}

#[tokio::test]
async fn a_changed_file_makes_an_allowed_program_new_again() {
    let (bench, what) = allowed().await;
    let program = module_folder(&bench).join(format!("export_bad{}", std::env::consts::EXE_SUFFIX));
    let mut bytes = std::fs::read(&program).expect("the program");
    bytes.push(0);
    std::fs::remove_file(&program).expect("removed");
    std::fs::write(&program, bytes).expect("another program");
    bench.commands.look_for_export_programs();
    let (_, standing) = row(&bench).module.expect("it reads");
    assert!(matches!(standing, Standing::Changed { .. }), "{standing:?}");
    let refused = start(&bench, &what, "honest", &bench.root.path().join("out")).await;
    assert!(refused.is_err(), "{refused:?}");
}

#[tokio::test]
async fn a_forgotten_program_is_new() {
    let (bench, _) = allowed().await;
    bench.commands.forget_export_program(MODULE.to_owned());
    let (_, standing) = row(&bench).module.expect("it reads");
    assert_eq!(standing, Standing::New);
}

/// An agent may ask for the list again and again: each time the programs are read, and what the person clicks then waits
/// for the end of it.
#[tokio::test]
async fn a_change_during_a_look_is_made_after_it() {
    let rest = Arc::new(ExportsApart(tokio::runtime::Handle::current()));
    let held = Arc::new(HeldTasks::new(PROGRAMS_TASK, rest));
    let bench = installed_on(held.clone());
    held.take().expect("the first look").await;
    let (file, _) = row(&bench).module.expect("it reads");

    bench.commands.look_for_export_programs();
    let grants = Grants { unprotected: true, ..Grants::default() };
    bench.commands.allow_export_program(PersonsAct::by_the_person(), file, grants);
    let (_, standing) = row(&bench).module.expect("it reads");
    assert_eq!(standing, Standing::New, "the look still runs");
    held.take().expect("the second look").await;
    let (_, standing) = row(&bench).module.expect("it reads");
    assert_eq!(standing, Standing::Allowed(grants));
    assert!(!held.has_held() && !bench.commands.export_programs().is_looking, "nothing is left to do");
}

/// What came of `call`, each approval it asks for given by the person.
async fn approved<T: Send + 'static>(bench: &Bench, call: impl Future<Output = T> + Send + 'static) -> T {
    let call = tokio::spawn(call);
    let begun = Instant::now();
    while !call.is_finished() {
        assert!(begun.elapsed() < NEVER, "the call never ends");
        let filter = sw_actors_api::ApprovalFilter { actor: None, pending: true };
        let pending = sw_actors_api::Actors::approvals(&bench.served.actors(), &Bench::person(), filter)
            .await
            .expect("readable");
        for approval in pending.iter() {
            let once = sw_api_types::AnswerOwned::Once;
            // one that ended meanwhile needs no answer
            sw_actors_api::Actors::answer(&bench.served.actors(), &Bench::person(), approval.id, once)
                .await
                .ok();
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
    call.await.expect("the call does not panic")
}

/// The command that saves the project as a new file.
const SAVE_AS: &str = "session.project.save_as";

/// Tries every command that reads or writes a file at `to` for the caller on `by`; the names of those that worked.
async fn reached(bench: &Bench, by: Connection, what: &ExportWhatOwned, to: &str) -> Vec<&'static str> {
    let cx = CallContext::local().with_connection(ConnectionId(by.0));
    let layout_file = MaxLen::new(to.to_owned()).expect("a short path");
    let mut worked = Vec::new();

    let (served, called, file) = (bench.served.clone(), cx, path(to));
    if approved(bench, async move { served.session().tapes().open_sound(&called, file, None, false).await.is_ok() }).await {
        worked.push("session.tapes.open_sound");
    }
    let (served, called, file) = (bench.served.clone(), cx, layout_file.clone());
    if approved(bench, async move { served.layouts().import(&called, file).await.is_ok() }).await {
        worked.push("layouts.import");
    }
    let (served, called, file) = (bench.served.clone(), cx, layout_file);
    let name = MaxLen::new(LAYOUT.to_owned()).expect("a short name");
    if approved(bench, async move { served.layouts().export(&called, name, file).await.is_ok() }).await {
        worked.push("layouts.export");
    }
    let (served, called, file, what) = (bench.served.clone(), cx, path(to), what.clone());
    let csv = MaxLen::new("tech.vhrd.scopewright/csv".to_owned()).expect("a short id");
    let none = MaxLen::new(String::new()).expect("none");
    if approved(bench, async move {
        served.session().exports().start(&called, what, csv, none, file, true).await.is_ok()
    })
    .await
    {
        worked.push("session.exports.start");
    }
    if saved_as(bench, by, Path::new(to)).await {
        worked.push(SAVE_AS);
    }
    worked
}

/// Whether the caller on `by` saves the project as `to`, which works only where no file lies yet.
async fn saved_as(bench: &Bench, by: Connection, to: &Path) -> bool {
    let cx = CallContext::local().with_connection(ConnectionId(by.0));
    let (served, project) = (bench.served.clone(), at(to));
    approved(bench, async move { served.session().project().save_as(&cx, project).await.is_ok() }).await
}

/// Whoever is not the person at the window, with every reach the settings give, writes neither the list of what is
/// allowed nor a program, and reads neither.
#[tokio::test]
async fn no_agent_or_script_reaches_the_programs_or_what_is_allowed() {
    let (bench, what) = installed().await;
    reach(&bench, (true, true));
    let layout = MaxLen::new(LAYOUT.to_owned()).expect("a short name");
    bench.served.layouts().save(&Bench::person(), layout).await.expect("a layout to export");
    let actors = bench.commands.actors();
    let now = bench.commands.clock().now();
    actors
        .join_script(SCRIPT, Connection::LOCAL, ("tidy", Trust::Every), now)
        .expect("a script of the person");
    let far = Joining {
        name: "claude@bench",
        kind: ActorKind::Agent,
        face: Face::Remote,
        client: None,
    };
    actors.join_named(FAR, (&far, Tile::far(5)), now).expect("an agent of another PC");

    // files that read: what is refused is the place, not what lies there
    let root = bench.root.path();
    let open = root.join("elsewhere");
    std::fs::create_dir_all(&open).expect("a folder");
    let layout = open.join("layout.json");
    let (name, file) = (MaxLen::new(LAYOUT.to_owned()).expect("short"), layout.to_str().expect("text").to_owned());
    let (layouts, person) = (bench.served.layouts(), Bench::person());
    let exported = layouts.export(&person, name, MaxLen::new(file).expect("short")).await;
    exported.expect("the person's export");
    clip(&open.join("clip.wav"));
    let closed = [root.join("export_modules"), root.join("modules"), module_folder(&bench)];
    for folder in &closed {
        std::fs::create_dir_all(folder).expect("a folder");
        for name in ["layout.json", "clip.wav"] {
            std::fs::copy(open.join(name), folder.join(name)).expect("a file that reads");
        }
    }
    let before: Vec<_> = closed.iter().map(|folder| sorted(files(folder))).collect();

    for by in [AGENT, SCRIPT, FAR] {
        for folder in &closed {
            for name in ["allowed.txt", "layout.json", "clip.wav", "export_new", "new.shape"] {
                let to = folder.join(name);
                let worked = reached(&bench, by, &what, to.to_str().expect("text")).await;
                assert_eq!(worked, Vec::<&str>::new(), "{by:?} at {}", to.display());
            }
        }
        let worked = reached(&bench, by, &what, "../export_modules/allowed.txt").await;
        assert_eq!(worked, Vec::<&str>::new(), "{by:?} by a relative path");
    }
    let after: Vec<_> = closed.iter().map(|folder| sorted(files(folder))).collect();
    assert_eq!(after, before, "nothing came, nothing went");
    let (_, standing) = row(&bench).module.expect("it reads");
    assert_eq!(standing, Standing::New, "and nothing is allowed");

    // the same calls work in another folder, so the place refused them
    let mut worked = Vec::new();
    for name in ["clip.wav", "layout.json", "new.json", "new"] {
        worked.extend(reached(&bench, AGENT, &what, open.join(name).to_str().expect("text")).await);
    }
    // the layout exported to each of these names keeps a project from being saved there
    if saved_as(&bench, AGENT, &open.join("project")).await {
        worked.push(SAVE_AS);
    }
    for call in [
        "session.tapes.open_sound",
        "layouts.import",
        "layouts.export",
        "session.exports.start",
        SAVE_AS,
    ] {
        assert!(worked.contains(&call), "{call} works nowhere: {worked:?}");
    }
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names
}
