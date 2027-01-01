//! Export programs (FILE-15): nothing starts before the person allows it, a bad program ends its own export only, and no
//! agent or script allows, adds or reaches one.
//!
//! The programs are real processes, so these tests run in real time. None decides by it: each waits for a state.

mod agreed;
mod called;
mod kept;
mod named;
mod on_path;
mod served;
mod signed;
mod tracks;
mod withdrawn;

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
use sw_export_programs::ProgramRow;
use sw_exports_api::{EXPORT_FORMAT_ID_MAX, ExportModuleState, ExportTargetOwned, ExportWhatOwned, Exports as _, SpectrumExportOwned};
use sw_layouts_api::Layouts as _;
use sw_session_api::{JobId, JobStateOwned, Jobs as _, Project as _, Session as _, SessionError, SpectrumWindow, Tapes as _};
use sw_session_host::{HeldTasks, Tasks};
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
/// The name of the work that calls a module.
const CALL_TASK: &str = "sw-call-module";
/// The name of the work that looks for programs and changes what is allowed.
const PROGRAMS_TASK: &str = "sw-programs";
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

/// Runs an export and a call of a module on a thread of its own, as the app does, so a test can cancel it; everything else at once.
struct ExportsApart(tokio::runtime::Handle);

impl Tasks for ExportsApart {
    fn spawn(&self, _name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        self.0.spawn(work);
        Ok(())
    }

    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        if name == EXPORT_TASK || name == CALL_TASK {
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
    install(&bench, "bad", PROGRAM);
    bench
        .commands
        .use_export_settings(&ExportsSettings { answer_max: NO_LIMIT, ..ExportsSettings::default() });
    bench.commands.use_export_programs(Relay { program: PROGRAM.into(), command: "relay".into() });
    bench
}

/// Puts `program` into the folder `name` of the person's modules, with its shape file. Where it lies then.
fn install(bench: &Bench, name: &str, program: &str) -> PathBuf {
    let folder = bench.root.path().join("modules").join(name);
    std::fs::create_dir_all(&folder).expect("a folder of the scratch folder");
    let installed = folder.join(format!("export_{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(program, &installed).expect("the program installed");
    let shaped = std::process::Command::new(&installed).arg("--shape").status().expect("it runs");
    assert!(shaped.success(), "the program writes its shape file");
    installed
}

/// [installed], and allowed by the person, also where this system protects nothing.
async fn allowed() -> (Bench, ExportWhatOwned) {
    allowed_with(Grants { unprotected: true, ..Grants::default() }).await
}

/// [installed], and allowed by the person with `grants`.
async fn allowed_with(grants: Grants) -> (Bench, ExportWhatOwned) {
    let (bench, what) = installed().await;
    bench.commands.module_programs().allow(PersonsAct::by_the_person(), row(&bench), grants);
    let (_, standing) = row(&bench).module.expect("it reads");
    assert!(matches!(standing, Standing::Allowed(_)), "{standing:?}");
    (bench, what)
}

/// The folder of the program's module.
fn module_folder(bench: &Bench) -> PathBuf {
    bench.root.path().join("modules").join("bad")
}

/// The one program found.
fn row(bench: &Bench) -> ProgramRow {
    let shown = bench.commands.module_programs().programs();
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

/// The name the commands have for `format` of the program.
fn id(format: &str) -> MaxLen<String, EXPORT_FORMAT_ID_MAX> {
    MaxLen::new(format!("{MODULE}/{format}")).expect("a short id")
}

/// The person's export of `what` as `format` of the program into `folder`, begun.
async fn start(bench: &Bench, what: &ExportWhatOwned, format: &str, folder: &Path) -> Result<JobId, CallError<SessionError>> {
    start_over(bench, what, format, (folder, &[])).await
}

/// [start], which may write over the files of `folder` that `replace` names.
async fn start_over(
    bench: &Bench,
    what: &ExportWhatOwned,
    format: &str,
    (folder, replace): (&Path, &[&str]),
) -> Result<JobId, CallError<SessionError>> {
    std::fs::create_dir_all(folder).expect("a scratch folder");
    let to = path(folder.join("tones").to_str().expect("text"));
    let format = id(format);
    let there = |name: &&str| ExportTargetOwned {
        path: path(folder.join(name).to_str().expect("text")),
        exists: true,
    };
    let files = MaxLen::new(replace.iter().map(there).collect()).expect("few files");
    let none = MaxLen::new(String::new()).expect("none");
    bench
        .served
        .session()
        .exports()
        .start(&Bench::person(), what.clone(), format, none, to, files)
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
    assert!(error.starts_with("Program \"Bad export\": "), "it names the program: {}", error.as_str());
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
    let listed = session.exports().modules(&Bench::person()).await.expect("the person reads the list");
    let module = listed.iter().find(|module| module.id.as_str() == MODULE).expect("listed");
    assert_eq!(module.state, ExportModuleState::New);
    assert!(module.why.is_some(), "why it is not usable");
    assert_eq!(module.says_formats.len(), 12, "what it would write");
    let listed = session.exports().modules(&Bench::agent()).await.expect("an agent reads the list");
    let module = listed.iter().find(|module| module.id.as_str() == MODULE).expect("listed for an agent too");
    assert_eq!(module.state, ExportModuleState::New);
    assert!(
        module.says_label.is_empty() && module.says_formats.is_empty() && module.groups.is_empty(),
        "{module:?}"
    );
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
    bench.commands.module_programs().look_again();
    let (_, standing) = row(&bench).module.expect("it reads");
    assert!(matches!(standing, Standing::Changed { .. }), "{standing:?}");
    let refused = start(&bench, &what, "honest", &bench.root.path().join("out")).await;
    assert!(refused.is_err(), "{refused:?}");
}

#[tokio::test]
async fn a_forgotten_program_is_new() {
    let (bench, _) = allowed().await;
    bench.commands.module_programs().forget(MODULE.to_owned());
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
    let asked = row(&bench);

    bench.commands.module_programs().look_again();
    let grants = Grants { unprotected: true, ..Grants::default() };
    bench.commands.module_programs().allow(PersonsAct::by_the_person(), asked, grants.clone());
    let (_, standing) = row(&bench).module.expect("it reads");
    assert_eq!(standing, Standing::New, "the look still runs");
    held.take().expect("the second look").await;
    let (_, standing) = row(&bench).module.expect("it reads");
    assert_eq!(standing, Standing::Allowed(grants));
    assert!(!held.has_held() && !bench.commands.module_programs().programs().is_looking, "nothing is left to do");
}

#[tokio::test]
async fn a_program_writes_over_named_files_only() {
    let (bench, what) = allowed().await;
    let folder = bench.root.path().join("out");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let kept = |name: &str| std::fs::read_to_string(folder.join(name)).expect("text") == "kept";
    for name in ["tones.txt", "tones_2.txt"] {
        std::fs::write(folder.join(name), "kept").expect("written");
    }
    let job = start_over(&bench, &what, "pair", (&folder, &["tones.txt"])).await.expect("begun");
    let JobStateOwned::Failed { error } = ended(&bench, job).await else {
        panic!("it wrote over a file that is not named")
    };
    assert!(error.contains("tones_2.txt"), "{}", error.as_str());
    assert!(kept("tones.txt") && kept("tones_2.txt"));

    let job = start_over(&bench, &what, "pair", (&folder, &["tones.txt", "tones_2.txt"])).await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    assert!(!kept("tones.txt") && !kept("tones_2.txt"));
    assert_eq!(sorted(files(&folder)), ["tones.txt", "tones_2.txt"]);
}

/// The names of the files the person would write as `format` into `folder`.
async fn targets(bench: &Bench, what: &ExportWhatOwned, format: &str, folder: &Path) -> Result<Vec<String>, CallError<SessionError>> {
    let to = path(folder.join("tones").to_str().expect("text"));
    let none = MaxLen::new(String::new()).expect("none");
    let session = bench.served.session();
    let told = session.exports().targets(&Bench::person(), what.clone(), id(format), none, to).await?;
    let name = |path: &str| Path::new(path).file_name().expect("a file").to_string_lossy().into_owned();
    Ok(told.iter().map(|target| name(target.path.0.as_str())).collect())
}

#[tokio::test]
async fn a_file_named_at_the_start_only_is_not_written_over() {
    let (bench, what) = allowed().await;
    let folder = bench.root.path().join("out");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    std::fs::write(folder.join("tones_2.txt"), "kept").expect("written");
    assert_eq!(targets(&bench, &what, "grows", &folder).await.expect("told"), ["tones.txt"]);
    let job = start(&bench, &what, "grows", &folder).await.expect("begun");
    let state = ended(&bench, job).await;
    assert!(matches!(state, JobStateOwned::Failed { .. }), "{state:?}");
    assert_eq!(files(&folder), ["tones_2.txt"]);
    assert_eq!(std::fs::read_to_string(folder.join("tones_2.txt")).expect("text"), "kept");
}

#[tokio::test]
async fn a_file_that_opens_as_a_program_is_refused() {
    let why = fails("opens", NO_LIMIT).await;
    assert!(why.contains("desktop"), "{why}");
}

/// The preview of `what` as `format`, asked for by an agent.
fn agents_preview(bench: &Bench, what: &ExportWhatOwned, format: &str) -> impl Future<Output = bool> + Send + 'static {
    let (served, what, format) = (bench.served.clone(), what.clone(), id(format));
    let none = MaxLen::new(String::new()).expect("none");
    async move { served.session().exports().preview(&Bench::agent(), what, format, none).await.is_ok() }
}

/// The agents have half of the places. As many calls that never end take them all, and leave them once dropped.
#[tokio::test]
async fn a_dropped_call_ends_its_program_and_agents_leave_places_to_the_person() {
    let (bench, what) = allowed().await;
    let folder = bench.root.path().join("out");
    let calls: Vec<_> = (0..8).map(|_| tokio::spawn(agents_preview(&bench, &what, "waits"))).collect();
    // those past the agents' share are refused at once
    let begun = Instant::now();
    while calls.iter().filter(|call| call.is_finished()).count() < 4 {
        assert!(begun.elapsed() < NEVER, "more than half of the places are taken");
        tokio::time::sleep(LOOK_EVERY).await;
    }
    let job = start(&bench, &what, "honest", &folder).await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done, "the person has a place");
    assert!(!agents_preview(&bench, &what, "honest").await, "the agents have none");
    for call in &calls {
        call.abort();
    }
    let begun = Instant::now();
    while !agents_preview(&bench, &what, "honest").await {
        assert!(begun.elapsed() < NEVER, "a dropped call keeps its place");
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// Waits until the person is asked about the preview of an agent.
async fn agents_preview_asks(bench: &Bench, what: &ExportWhatOwned) {
    let preview = tokio::spawn(agents_preview(bench, what, "honest"));
    let begun = Instant::now();
    let is_asked = async || {
        let filter = sw_actors_api::ApprovalFilter { actor: None, pending: true };
        let pending = sw_actors_api::Actors::approvals(&bench.served.actors(), &Bench::person(), filter).await;
        !pending.expect("readable").is_empty()
    };
    while !is_asked().await {
        assert!(!preview.is_finished(), "nobody was asked");
        assert!(begun.elapsed() < NEVER, "neither asked nor answered");
        tokio::time::sleep(LOOK_EVERY).await;
    }
    preview.abort();
}

#[tokio::test]
async fn an_agent_asks_before_a_program_with_the_network_gets_the_data() {
    let (bench, what) = allowed_with(Grants { unprotected: true, network: true, ..Grants::default() }).await;
    agents_preview_asks(&bench, &what).await;
    let told = targets(&bench, &what, "honest", &bench.root.path().join("out")).await;
    assert_eq!(told.expect("the person is not asked"), ["tones.txt"]);
}

/// What came of `call`, each approval it asks for given by the person.
pub(crate) async fn approved<T: Send + 'static>(bench: &Bench, call: impl Future<Output = T> + Send + 'static) -> T {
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
        let over = ExportTargetOwned { path: file.clone(), exists: true };
        let over = MaxLen::new(vec![over]).expect("one file");
        served.session().exports().start(&called, what, csv, none, file, over).await.is_ok()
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
    actors.join_named(FAR, (&far, Tile::far(5, "build")), now).expect("an agent of another PC");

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
