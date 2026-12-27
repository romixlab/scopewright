//! What this PC keeps for every project, and what is attached (DATA-8).

use crate::Bench;
use crate::data::{answer_next, in_project, path, use_asks};
use crate::data_files::{NOTES, api_error, part, put, read};
use crate::data_shown::{let_after, nothing, over};
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{AnswerOwned, DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{
    Data as _, DataCellOwned, DataError, DiskError, EntryQueryOwned, EntrySort, NewPlaceOwned, PATHS_MAX, PartWanted, PathError, RowPick,
    RowQueryOwned,
};
use sw_commands::Served;
use sw_data::files::Elsewhere;
use sw_script_api::{NewScriptOwned, ScriptInfoOwned, ScriptUse, Scripts as _, TextChangeOwned};
use sw_session_api::{FilePathOwned, History as _, JobId, JobStateOwned, Session as _};
use sw_settings::{AgentsSettings, DataAsk};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, ErrorKind};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Index};

fn paths(all: &[&str]) -> MaxLen<Vec<DataPathOwned>, PATHS_MAX> {
    MaxLen::new(all.iter().map(|at| path(at)).collect()).expect("few")
}

fn on_pc(at: &str) -> DataRefOwned {
    DataRefOwned { place: DataPlaceOwned::Pc, path: path(at) }
}

fn library(bench: &Bench, at: &str) -> PathBuf {
    bench.root.path().join("library").join(at)
}

async fn done(bench: &Bench, job: Result<JobId, CallError<DataError>>) {
    assert_eq!(bench.ended(job.expect("a job")).await, JobStateOwned::Done);
}

async fn keep(bench: &Bench, cx: &CallContext, at: &str, replace: bool) -> Result<JobId, CallError<DataError>> {
    bench.served.data().keep_on_pc(cx, paths(&[at]), replace).await
}

async fn take(bench: &Bench, cx: &CallContext, at: DataRefOwned, replace: bool) -> Result<JobId, CallError<DataError>> {
    bench.served.data().take_from_pc(cx, MaxLen::new(vec![at]).expect("one"), replace).await
}

async fn listed(bench: &Bench, place: DataPlaceOwned) -> Vec<String> {
    let all = EntryQueryOwned {
        place,
        under: None,
        kind: None,
        text: None,
        sort: EntrySort::Path,
    };
    let page = bench.served.data().list(&Bench::agent(), all, None).await.expect("readable");
    page.entries.iter().map(|entry| entry.path.0.to_string()).collect()
}

async fn text_at(bench: &Bench, at: DataRefOwned) -> String {
    let lines = PartWanted::LinesFrom { line: Index::new(0), lines: Count::new(9) };
    let part = bench.served.data().read_file(&Bench::agent(), at, lines).await.expect("readable");
    match part.content {
        sw_api::sw_data_api::PartContentOwned::Text(text) => text.into_inner(),
        other => panic!("a text: {other:?}"),
    }
}

async fn attach(bench: &Bench, cx: &CallContext, name: &str, at: &str) -> Result<(), CallError<DataError>> {
    let place = NewPlaceOwned {
        name: MaxLen::new(name.to_owned()).expect("short"),
        path: FilePathOwned(MaxLen::new(at.to_owned()).expect("short")),
    };
    bench.served.data().attach(cx, place).await
}

/// What a tile of the app reads its entry from.
#[tokio::test(start_paused = true)]
async fn a_tile_finds_what_this_pc_keeps_and_nothing_of_the_project() {
    let bench = Bench::on_files();
    let person = Bench::person();
    put(&bench, &person, NOTES, "# Notes").await;
    done(&bench, keep(&bench, &person, NOTES, false).await).await;
    let find = bench.commands.elsewhere();
    let Ok(Elsewhere::File(notes)) = find(&on_pc(NOTES)) else {
        panic!("a file")
    };
    assert_eq!(notes.read_at(Bytes::new(0)).expect("readable"), b"# Notes");
    let of_project = DataRefOwned { place: DataPlaceOwned::Project, path: path(NOTES) };
    let why = |at: &DataRefOwned| find(at).expect_err("nothing is there");
    assert_eq!(why(&of_project), DataError::Path { why: PathError::NoPlace });
    assert_eq!(why(&on_pc("files/none.txt")), DataError::Path { why: PathError::NothingThere });
    assert_eq!(why(&on_pc("files/../../notes.txt")), DataError::Path { why: PathError::NothingThere });
}

#[tokio::test(start_paused = true)]
async fn what_is_kept_on_this_pc_is_read_there_and_taken_back() {
    let bench = Bench::on_files();
    let (agent, person) = (Bench::agent(), Bench::person());
    put(&bench, &person, NOTES, "# Notes").await;
    crate::data_tables::fill(&bench, &person, false, &[1.0, 2.0]).await.expect("a table");
    let table = listed(&bench, DataPlaceOwned::Project)
        .await
        .into_iter()
        .find(|at| at.starts_with("data/"))
        .expect("a table");
    done(&bench, keep(&bench, &agent, NOTES, false).await).await;
    done(&bench, keep(&bench, &person, &table, false).await).await;
    assert_eq!(listed(&bench, DataPlaceOwned::Pc).await, [table.as_str(), NOTES]);
    assert_eq!(text_at(&bench, on_pc(NOTES)).await, "# Notes");
    let query = RowQueryOwned {
        at: on_pc(&table),
        columns: MaxLen::default(),
        from: Index::new(0),
        to: None,
        pick: RowPick::Every,
    };
    let rows = bench.served.data().rows(&agent, query).await.expect("readable");
    let cells: Vec<_> = rows.rows.iter().map(|row| row.cells[0].clone()).collect();
    assert_eq!(cells, [DataCellOwned::Number(1.0), DataCellOwned::Number(2.0)]);
    let detail = bench.served.data().describe(&agent, on_pc(&table), None).await.expect("described");
    assert_eq!(detail.info.path.0.as_str(), table);

    let again = keep(&bench, &agent, NOTES, false).await;
    assert_eq!(api_error(again), DataError::Disk { why: DiskError::Exists });
    let there = take(&bench, &agent, on_pc(NOTES), false).await;
    assert_eq!(api_error(there), DataError::Path { why: PathError::Taken });
    bench.served.data().remove(&person, paths(&[NOTES])).await.expect("removed");
    done(&bench, take(&bench, &person, on_pc(NOTES), false).await).await;
    assert_eq!(read(&bench, &person, NOTES).await.expect("readable"), "# Notes");
    bench.served.session().history().undo(&person).await.expect("one step");
    assert_eq!(api_error(read(&bench, &person, NOTES).await), DataError::Path { why: PathError::NothingThere });
}

/// The scripts of the project, as the person sees them.
async fn scripts(bench: &Bench) -> Vec<ScriptInfoOwned> {
    bench.served.scripts().list(&Bench::person()).await.expect("readable").into_inner()
}

#[tokio::test(start_paused = true)]
async fn a_script_from_this_pc_gets_no_rights() {
    let bench = crate::scripts::with_scripts(Bench::on_files());
    let person = Bench::person();
    let text = |text: &str| MaxLen::new(text.to_owned()).expect("short");
    let own = NewScriptOwned {
        name: MaxLen::new("mean".to_owned()).expect("short"),
        used_as: ScriptUse::Analysis,
        text: text("// the person's"),
    };
    bench.served.scripts().create(&person, own).await.expect("made");
    assert!(!scripts(&bench).await[0].waits, "the person wrote it here");

    std::fs::create_dir_all(library(&bench, "scripts")).expect("a folder");
    std::fs::write(library(&bench, "scripts/mean.rhai"), "// from elsewhere").expect("written");
    let there = take(&bench, &person, on_pc("scripts/mean"), false).await;
    assert_eq!(api_error(there), DataError::Path { why: PathError::Taken });
    done(&bench, take(&bench, &person, on_pc("scripts/mean"), true).await).await;
    let all = scripts(&bench).await;
    assert_eq!((all.len(), all[0].used_as), (1, ScriptUse::Analysis), "it is the same script");
    assert!(all[0].waits, "nobody here wrote this text");
}

#[tokio::test(start_paused = true)]
async fn a_folder_is_attached_by_the_person_and_an_agent_sees_no_path() {
    let bench = Bench::on_files();
    let (data, agent, person) = (bench.served.data(), Bench::agent(), Bench::person());
    let folder = bench.root.path().join("measured");
    std::fs::create_dir(&folder).expect("made");
    std::fs::write(folder.join("run.txt"), "one").expect("written");
    let at = folder.to_str().expect("a plain path").to_owned();
    attach(&bench, &person, "lab", &at).await.expect("attached");
    let of = |place: DataPlaceOwned, places: &[sw_api::sw_data_api::PlaceInfoOwned]| places.iter().find(|one| one.place == place).cloned();
    let lab = DataPlaceOwned::Attached(MaxLen::new("lab".to_owned()).expect("short"));
    let seen = of(lab.clone(), &data.places(&person).await.expect("listed")).expect("it is attached");
    assert!(seen.path.is_some() && seen.is_here);
    assert!(data.places(&agent).await.expect("listed").iter().all(|place| place.path.is_none()));
    assert_eq!(listed(&bench, lab.clone()).await, ["files/run.txt"]);
    let run = DataRefOwned { place: lab.clone(), path: path("files/run.txt") };
    assert_eq!(text_at(&bench, run.clone()).await, "one");
    done(&bench, take(&bench, &agent, run, false).await).await;
    assert_eq!(text_at(&bench, in_project("files/run.txt")).await, "one");
    data.detach(&person, MaxLen::new("lab".to_owned()).expect("short")).await.expect("let go");
    assert!(folder.join("run.txt").exists());

    // what the app keeps for itself holds rights and logins
    let own = bench.root.path().join("allowed_agents");
    std::fs::create_dir_all(&own).expect("made");
    for closed in [own.as_path(), bench.root.path()] {
        let refused = attach(&bench, &person, "own", closed.to_str().expect("a plain path")).await;
        assert_eq!(api_error(refused), DataError::Disk { why: DiskError::Refused }, "{closed:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_attaches_only_after_a_yes_and_within_its_reach() {
    let bench = Bench::on_files();
    bench
        .commands
        .use_agents_settings(AgentsSettings { read_anywhere: false, ..AgentsSettings::default() });
    let served = Arc::clone(&bench.served);
    let call = tokio::spawn(async move {
        let place = NewPlaceOwned {
            name: MaxLen::new("etc".to_owned()).expect("short"),
            path: FilePathOwned(MaxLen::new("/etc".to_owned()).expect("short")),
        };
        served.data().attach(&Bench::agent(), place).await
    });
    assert_eq!(answer_next(&bench, AnswerOwned::Once).await.0, "data.attach");
    let refused = call.await.expect("the task ends");
    assert_eq!(api_error(refused), DataError::Disk { why: DiskError::Refused });
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_before_it_replaces_what_this_pc_keeps() {
    let bench = Bench::on_files();
    use_asks(&bench, &[DataAsk::Remove], false);
    let agent = Bench::agent();
    put(&bench, &agent, NOTES, "one").await;
    done(&bench, keep(&bench, &agent, NOTES, false).await).await;
    let next = sw_api::sw_data_api::NewPartOwned { replace: true, ..part(NOTES, 0, "two", true) };
    bench.served.data().put_file(&agent, next).await.expect("its own file");
    let served = Arc::clone(&bench.served);
    let call = tokio::spawn(async move { served.data().keep_on_pc(&Bench::agent(), paths(&[NOTES]), true).await });
    assert_eq!(answer_next(&bench, AnswerOwned::Once).await.0, "data.keep_on_pc");
    done(&bench, call.await.expect("the task ends")).await;
    assert_eq!(std::fs::read_to_string(library(&bench, NOTES)).expect("kept"), "two");
}

/// What every project uses goes for good, so no agent does it, whatever its policy says.
#[tokio::test(start_paused = true)]
async fn only_the_person_renames_and_removes_on_this_pc() {
    let bench = Bench::on_files();
    let (agent, person) = (Bench::agent(), Bench::person());
    put(&bench, &person, NOTES, "# Notes").await;
    done(&bench, keep(&bench, &person, NOTES, false).await).await;
    let data = bench.served.data();
    let to = || path("files/kept.md");
    let renamed = data.rename_on_pc(&agent, path(NOTES), to()).await.expect_err("refused");
    let removed = data.remove_on_pc(&agent, paths(&[NOTES])).await.expect_err("refused");
    assert_eq!((renamed.kind(), removed.kind()), (Some(ErrorKind::Denied), Some(ErrorKind::Denied)));
    assert_eq!(listed(&bench, DataPlaceOwned::Pc).await, [NOTES]);

    data.rename_on_pc(&person, path(NOTES), to()).await.expect("renamed");
    assert_eq!(listed(&bench, DataPlaceOwned::Pc).await, ["files/kept.md"]);
    data.remove_on_pc(&person, paths(&["files/kept.md"])).await.expect("removed");
    assert!(listed(&bench, DataPlaceOwned::Pc).await.is_empty());
    assert_eq!(listed(&bench, DataPlaceOwned::Project).await, [NOTES], "the project keeps its own");
}

const CHANGED: DataError = DataError::Path { why: PathError::Changed };

/// The person's newer text of [NOTES] in the project.
async fn newer(bench: &Bench, text: &str) {
    let put = over(part(NOTES, 0, text, true));
    bench.served.data().put_file(&Bench::person(), put).await.expect("their own");
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_keep_on_this_pc_is_for_what_was_shown() {
    let bench = Bench::on_files();
    use_asks(&bench, &[DataAsk::TakeOut], false);
    let kept = || std::fs::read_to_string(library(&bench, NOTES)).ok();
    put(&bench, &Bench::person(), NOTES, "one").await;
    let call = async |served: Arc<Served>| served.data().keep_on_pc(&Bench::agent(), paths(&[NOTES]), true).await;
    let (asked, job) = let_after(&bench, call, newer(&bench, "two")).await;
    assert_eq!(asked.says.as_str(), "wants to keep \"notes.md\" on this PC, for every project: version 1");
    assert_eq!(api_error(job), CHANGED, "of the project");
    assert_eq!(kept(), None);
    let (_, job) = let_after(&bench, call, nothing()).await;
    done(&bench, job).await;
    assert_eq!(kept().as_deref(), Some("two"));

    let theirs = async { std::fs::write(library(&bench, NOTES), "theirs").expect("written") };
    let (asked, job) = let_after(&bench, call, theirs).await;
    let says = "wants to keep \"notes.md\" on this PC, for every project: version 2, over what this PC keeps there";
    assert_eq!(asked.says.as_str(), says);
    assert_eq!(api_error(job), CHANGED, "of this PC");
    assert_eq!(kept().as_deref(), Some("theirs"));
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_keep_a_table_or_a_script_is_for_the_one_shown() {
    let bench = crate::scripts::with_scripts(Bench::on_files());
    use_asks(&bench, &[DataAsk::TakeOut], false);
    let person = Bench::person();
    crate::data_tables::fill(&bench, &person, false, &[1.0]).await.expect("a table");
    let table = listed(&bench, DataPlaceOwned::Project).await.remove(0);
    write_script(&bench, "one").await;
    for at in [table.as_str(), "scripts/mean"] {
        let call = {
            let of = paths(&[at]);
            async move |served: Arc<Served>| served.data().keep_on_pc(&Bench::agent(), of, false).await
        };
        let change = async {
            crate::data_tables::fill(&bench, &person, true, &[2.0]).await.expect("another table");
            write_script(&bench, "two").await;
        };
        let (_, job) = let_after(&bench, call, change).await;
        assert_eq!(api_error(job), CHANGED, "{at}");
    }
    assert!(listed(&bench, DataPlaceOwned::Pc).await.is_empty());
}

/// Writes the person's script `mean`, over the one there.
async fn write_script(bench: &Bench, text: &str) {
    let text = || MaxLen::new(text.to_owned()).expect("short");
    let (scripts, person) = (bench.served.scripts(), Bench::person());
    if let Some(there) = self::scripts(bench).await.into_iter().next() {
        let whole = TextChangeOwned::Whole(text());
        scripts.edit(&person, there.script, there.revision, whole).await.expect("edited");
    } else {
        let name = MaxLen::new("mean".to_owned()).expect("short");
        let own = NewScriptOwned { name, used_as: ScriptUse::Program, text: text() };
        scripts.create(&person, own).await.expect("made");
    }
}

async fn script_text(bench: &Bench) -> String {
    let script = scripts(bench).await[0].script;
    let text = bench.served.scripts().get(&Bench::person(), script).await.expect("there");
    text.text.into_inner()
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_replace_from_this_pc_is_for_what_lies_there() {
    let bench = crate::scripts::with_scripts(Bench::on_files());
    use_asks(&bench, &[DataAsk::Remove], false);
    let person = Bench::person();
    put(&bench, &person, NOTES, "kept").await;
    write_script(&bench, "// kept").await;
    let both = [NOTES, "scripts/mean"];
    let keeping = bench.served.data().keep_on_pc(&person, paths(&both), false).await;
    done(&bench, keeping).await;
    newer(&bench, "one").await;
    write_script(&bench, "// one").await;
    let take = |at: &str| {
        let of = MaxLen::new(vec![on_pc(at)]).expect("one");
        async move |served: Arc<Served>| served.data().take_from_pc(&Bench::agent(), of, true).await
    };
    let (asked, job) = let_after(&bench, take(NOTES), newer(&bench, "two")).await;
    assert_eq!(asked.says.as_str(), "wants to replace \"notes.md\", which you put in");
    assert_eq!(api_error(job), CHANGED);
    assert_eq!(read(&bench, &person, NOTES).await.expect("readable"), "two");
    let (_, job) = let_after(&bench, take("scripts/mean"), write_script(&bench, "// two")).await;
    assert_eq!(api_error(job), CHANGED);
    assert_eq!(script_text(&bench).await, "// two");

    for at in both {
        let (_, job) = let_after(&bench, take(at), nothing()).await;
        done(&bench, job).await;
    }
    assert_eq!(read(&bench, &person, NOTES).await.expect("readable"), "kept");
    assert_eq!(script_text(&bench).await, "// kept");
}
