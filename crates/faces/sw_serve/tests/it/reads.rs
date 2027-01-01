//! The files of this PC that an agent of another PC reads: outside the app's folders the person is asked first (AI-32).

use crate::reach::{ask, ended, far, named_script, on_files, on_folder, saved};
use crate::{Bench, Client, until};
use serde_json::{Value, json};
use std::path::Path;
use sw_actors::Connection;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{AnswerOwned, ApprovalOwned, KeepsOwned};
use sw_api::sw_script_api::{ScriptId, ScriptRunId, ScriptRunOn, ScriptRunSpec, Scripts as _};
use sw_api::sw_session_api::{AlignmentOwned, Project as _, ProjectPathOwned, Session as _};
use sw_chart_tracks::{CHART_VIEW, ChartKind, Spec};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

const WORDS: &str = "a,b\n1,wordsofthefile\n";

/// A bench with the importer, and a file outside the app's folders.
fn bench() -> (Bench, std::path::PathBuf) {
    let bench = on_files();
    bench.commands.use_importer(sw_data::import::Importer::in_place());
    let home = bench.folder.path().canonicalize().expect("exists").join("home");
    std::fs::create_dir_all(&home).expect("made");
    let file = home.join("notes.csv");
    std::fs::write(&file, WORDS).expect("written");
    (bench, file)
}

/// The arguments of a look into the data file at `path`.
fn preview(path: &Path) -> Value {
    json!({ "from": { "Disk": path.to_str().expect("UTF-8") }, "choices": null })
}

/// The one question that waits, answered with `answer`.
async fn answers(bench: &Bench, answer: AnswerOwned) -> ApprovalOwned {
    until("the call waits for the person", || bench.waiting() == 1).await;
    let (actors, now) = (bench.commands.actors(), bench.commands.now());
    let asked = actors.approvals(ApprovalFilter { actor: None, pending: true }, now).remove(0);
    actors.answer(Connection::LOCAL, asked.id, answer, now).expect("answered");
    asked
}

/// The agents go on after a refusal.
fn resumed(bench: &Bench) {
    let actors = bench.commands.actors();
    for actor in actors.list() {
        actors.resume(Connection::LOCAL, actor.id).expect("it is known");
    }
}

fn no() -> AnswerOwned {
    AnswerOwned::Refuse { why: MaxLen::new("private".to_owned()).expect("short") }
}

/// The client's call and the question it waited with.
async fn asked(
    bench: &Bench,
    client: &Client,
    (tool, path, args): (&'static str, &str, Value),
    answer: AnswerOwned,
) -> (String, ApprovalOwned) {
    let ((_, text), asked) = tokio::join!(ask(client, tool, path, args), answers(bench, answer));
    assert_eq!(asked.path.as_str(), path);
    (text, asked)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_of_another_pc_asks_before_it_reads_a_file_elsewhere() {
    let (bench, file) = bench();
    let (client, _host, _shown, _door) = far(&bench).await;
    let look = |path: &Path| ("query", "data.preview_import", preview(path));

    let (refused, question) = asked(&bench, &client, look(&file), no()).await;
    assert!(!refused.contains("wordsofthefile"), "{refused}");
    assert_eq!(question.reads.as_ref().map(|file| file.as_str()), file.to_str(), "the whole path");
    assert!(question.runs_on.is_some_and(|pc| pc.contains("build")), "the PC");
    assert!(question.grants.is_none(), "no grant for the session covers it");
    assert!(matches!(&question.keeps, KeepsOwned::For { program } if program.as_str() == "Claude"));

    resumed(&bench);
    let missing = file.with_file_name("none.csv");
    let nowhere = file.with_file_name("link.csv");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&missing, &nowhere).expect("linked");
    for path in [missing, nowhere] {
        let (also_refused, _) = asked(&bench, &client, look(&path), no()).await;
        assert_eq!(also_refused, refused, "a missing file has the same answer");
        resumed(&bench);
    }

    let (read, _) = asked(&bench, &client, look(&file), AnswerOwned::Once).await;
    assert!(read.contains("wordsofthefile"), "{read}");
    let (again, _) = asked(&bench, &client, look(&file), AnswerOwned::Once).await;
    assert!(again.contains("wordsofthefile"), "once is for one call: {again}");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_link_out_of_the_apps_folder_is_asked_about_by_the_file_it_leads_to() {
    let (bench, file) = bench();
    let folders = sw_paths::Folders::under(bench.folder.path().join("app"));
    std::fs::create_dir_all(folders.imports()).expect("made");
    let link = folders.imports().join("run.csv");
    std::os::unix::fs::symlink(&file, &link).expect("linked");
    let (client, _host, _shown, _door) = far(&bench).await;
    let call = ("query", "data.preview_import", preview(Path::new("run.csv")));
    let (read, question) = asked(&bench, &client, call.clone(), AnswerOwned::Once).await;
    assert_eq!(question.reads.as_ref().map(|file| file.as_str()), file.to_str());
    assert!(read.contains("wordsofthefile"), "{read}");

    let other = file.with_file_name("other.csv");
    std::fs::write(&other, "a\nanotherfile\n").expect("written");
    let turned = async {
        until("the call waits", || bench.waiting() == 1).await;
        std::fs::remove_file(&link).expect("removed");
        std::os::unix::fs::symlink(&other, &link).expect("linked");
        answers(&bench, AnswerOwned::Once).await
    };
    let ((_, read), _) = tokio::join!(ask(&client, call.0, call.1, call.2), turned);
    assert!(!read.contains("anotherfile"), "what was judged is read: {read}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_in_the_apps_folders_and_an_open_project_are_read_unasked() {
    let (bench, file) = bench();
    let folders = sw_paths::Folders::under(bench.folder.path().join("app"));
    std::fs::create_dir_all(folders.imports()).expect("made");
    std::fs::write(folders.imports().join("run.csv"), WORDS).expect("written");
    let project = file.with_file_name("mine.wwt");
    saved(&bench, &project).await;
    let (client, _host, _shown, _door) = far(&bench).await;
    let (is_error, text) = ask(&client, "query", "data.preview_import", preview(Path::new("run.csv"))).await;
    assert!(!is_error && text.contains("wordsofthefile"), "{text}");
    crate::asks::runs(&bench, &client, ("session.open", json!({ "path": project.to_str() }))).await;
    assert_eq!(bench.waiting(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_of_an_agent_of_another_pc_asks_too() {
    let (bench, file) = bench();
    let clip = file.with_file_name("voice.wav");
    sw_sound_testkit::Clip { rate: 48_000, bytes: 2 }.wav(&clip, &[1, 2, 3, 4]).expect("written");
    let (client, _host, _shown, _door) = far(&bench).await;
    let text = format!("print(session.tapes.file_time({:?})); print(\"past it\");", clip.to_str().expect("UTF-8"));
    let run = named_script(&client, ("reads", &text)).await;
    let question = answers(&bench, no()).await;
    assert_eq!(question.reads.as_ref().map(|file| file.as_str()), clip.to_str());
    let (status, output) = ended(&client, &run).await;
    assert!(!output.contains("past it"), "{output}\n{status}");
}

/// A project of the app's folder that shows two of other folders, as a comparison does.
#[tokio::test(flavor = "multi_thread")]
async fn a_project_that_refers_to_one_elsewhere_opens_once_the_person_has_that_open() {
    let (bench, file) = bench();
    let person = CallContext::local();
    let served = bench.commands.clone().served();
    let [first, second] = ["first.wwt", "second.wwt"].map(|name| file.with_file_name(name));
    saved(&bench, &first).await;
    let one = bench.commands.focused();
    let two = served.session().new(&person, MaxLen::new("second".to_owned()).expect("short")).await.expect("made");
    served.session().attach(&person, two).await.expect("there");
    saved(&bench, &second).await;
    let both = MaxLen::new(vec![one, two]).expect("two");
    let compared = served.session().compare(&person, both, AlignmentOwned::Wall).await.expect("compared");
    for session in [compared, one, two] {
        served.session().attach(&person, session).await.expect("open");
        served.session().project().close(&person).await.expect("closed");
    }
    let projects = sw_paths::Folders::under(bench.folder.path().join("app")).projects();
    let name = "first-vs-second.compare.wwt";
    assert!(projects.join(name).is_file(), "it is in the app's folder");

    let (client, _host, _shown, _door) = far(&bench).await;
    let opens = || ("session.open", json!({ "path": name }));
    let (_, text) = ask(&client, "execute", opens().0, opens().1).await;
    assert!(text.contains("PathRefused"), "{text}");
    for project in [&first, &second] {
        let path = MaxLen::new(project.to_str().expect("UTF-8").to_owned()).expect("short");
        served.session().open(&person, ProjectPathOwned(path)).await.expect("opened");
    }
    crate::asks::runs(&bench, &client, opens()).await;
}

/// The person looks at what the script `script` does and runs it, as from the window.
async fn person_runs(bench: &Bench, script: ScriptId) -> ScriptRunId {
    let person = CallContext::local();
    let served = bench.commands.clone().served();
    let report = served.scripts().check(&person, script).await.expect("checked");
    assert!(
        report
            .calls
            .iter()
            .any(|call| call.path.as_ref().is_some_and(|path| path.as_str() == "session.tapes.file_time"))
    );
    let spec = ScriptRunSpec {
        script,
        revision: report.revision,
        on: ScriptRunOn::Session,
        seen: Some(report.list),
    };
    served.scripts().run(&person, spec).await.expect("it runs")
}

/// Waits for the end of the person's `run`; what it printed.
async fn printed(bench: &Bench, run: ScriptRunId) -> String {
    let person = CallContext::local();
    let served = bench.commands.clone().served();
    for _ in 0..500 {
        if served.scripts().status(&person, run).await.expect("known").ended.is_some() {
            break;
        }
        tokio::time::sleep(core::time::Duration::from_millis(10)).await;
    }
    format!("{:?}", served.scripts().output(&person, run, ww_si::Index::new(0), 100).await.expect("read"))
}

/// The scripts of the project in the person's window, by name.
async fn scripts(bench: &Bench) -> Vec<(String, ScriptId)> {
    let served = bench.commands.clone().served();
    let all = served.scripts().list(&CallContext::local()).await.expect("listed").into_inner();
    all.into_iter().map(|info| (info.name.to_string(), info.script)).collect()
}

/// A bench with a clip outside the app's folders, and a script that reads it.
fn with_clip(bench: &Bench) -> (std::path::PathBuf, String) {
    let clip = bench.folder.path().canonicalize().expect("exists").join("voice.wav");
    sw_sound_testkit::Clip { rate: 48_000, bytes: 2 }.wav(&clip, &[1, 2, 3, 4]).expect("written");
    let text = format!("session.tapes.file_time({:?}); print(\"past it\");", clip.to_str().expect("UTF-8"));
    (clip, text)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_an_agent_of_another_pc_wrote_asks_also_when_the_person_runs_it() {
    let bench = on_files();
    let (clip, text) = with_clip(&bench);
    let project = bench.folder.path().join("app").join("projects").join("mine.wwt");
    std::fs::create_dir_all(project.parent().expect("a folder")).expect("made");
    saved(&bench, &project).await;
    let person = CallContext::local();
    let served = bench.commands.clone().served();
    {
        let (client, _host, _shown, _door) = far(&bench).await;
        let new = json!({ "script": { "name": "theirs", "used_as": "Program", "text": text } });
        let (is_error, made) = ask(&client, "execute", "scripts.create", new).await;
        assert!(!is_error, "{made}");
    }
    let theirs = scripts(&bench).await.remove(0).1;
    let run = person_runs(&bench, theirs).await;
    let question = answers(&bench, no()).await;
    assert_eq!(question.reads.as_ref().map(|file| file.as_str()), clip.to_str());
    assert!(question.runs_on.as_ref().is_some_and(|pc| pc.contains("build")), "{question:?}");
    assert!(
        matches!(&question.keeps, KeepsOwned::For { program } if program.as_str() == "Claude"),
        "{question:?}"
    );
    assert!(!printed(&bench, run).await.contains("past it"));
    resumed(&bench);

    // the person's own script is asked nothing, whatever it reads
    let own = sw_api::sw_script_api::NewScriptOwned {
        name: MaxLen::new("mine".to_owned()).expect("short"),
        used_as: sw_api::sw_script_api::ScriptUse::Program,
        text: MaxLen::new(format!("// mine\n{text}")).expect("short"),
    };
    let own = served.scripts().create(&person, own).await.expect("made");
    let run = person_runs(&bench, own).await;
    assert!(printed(&bench, run).await.contains("past it"));
    served.session().project().save(&person).await.expect("saved");
    served.session().project().close(&person).await.expect("closed");
    let folder = bench.folder;
    drop((served, bench.commands));

    // after a restart nobody of then is here, and the text is still theirs
    let again = on_folder(folder);
    again
        .commands
        .use_scripts(std::sync::Arc::new(sw_script_rhai::Rhai), sw_settings::ScriptsSettings::default());
    let path = MaxLen::new(project.to_str().expect("UTF-8").to_owned()).expect("short");
    again
        .commands
        .clone()
        .served()
        .session()
        .open(&person, ProjectPathOwned(path))
        .await
        .expect("opened");
    for (name, asks) in [("theirs", true), ("mine", false)] {
        let script = scripts(&again).await.into_iter().find(|(called, _)| called == name).expect("kept").1;
        let run = person_runs(&again, script).await;
        if asks {
            let asked = answers(&again, AnswerOwned::Once).await;
            assert!(matches!(&asked.keeps, KeepsOwned::For { program } if program.as_str() == "Claude"), "{asked:?}");
        }
        assert!(printed(&again, run).await.contains("past it"), "{name}");
        assert_eq!(again.waiting(), 0);
    }
}

/// The description of a line through the points in the table `file`.
fn chart(file: &str) -> Value {
    json!({ "chart": 1, "kind": "fit", "data": { "csv": file }, "input": { "x": "I", "y": "U" } })
}

/// A chart reads one file outside the app's folders, the one the person was asked about.
#[tokio::test(flavor = "multi_thread")]
async fn a_chart_of_a_file_elsewhere_asks_for_that_file() {
    let (bench, file) = bench();
    let table = file.with_file_name("iv.csv");
    std::fs::write(&table, "I (mA),U (V)\n1,0.5\n2,1.1\n3,1.4\n4,2.0\n").expect("written");
    let args = json!({ "chart": chart(table.to_str().expect("UTF-8")) });
    let (client, _host, _shown, _door) = far(&bench).await;
    let call = ask(&client, "query", "charts.read", args.clone());
    let (answer, question) = tokio::join!(call, answers(&bench, AnswerOwned::Once));
    assert_eq!(question.reads.as_ref().map(|file| file.as_str()), table.to_str());
    ok(answer);
    // once was for that call
    let call = ask(&client, "query", "charts.read", args);
    let ((is_error, told), _question) = tokio::join!(call, answers(&bench, no()));
    assert!(is_error, "{told}");
}

/// One yes covers a file for the whole call, also where the chart uses it more than once.
#[tokio::test(flavor = "multi_thread")]
async fn a_chart_that_uses_a_file_elsewhere_twice_asks_once() {
    let (bench, file) = bench();
    let table = file.with_file_name("iv.csv");
    std::fs::write(&table, "I (mA),U (V)\n1,0.5\n2,1.1\n3,1.4\n4,2.0\n").expect("written");
    let name = table.to_str().expect("UTF-8");
    let mut twice = chart(name);
    twice["input"]["y"] = json!({ "csv": name, "column": "U" });
    let (client, _host, _shown, _door) = far(&bench).await;
    let call = ask(&client, "query", "charts.read", json!({ "chart": twice }));
    let (answer, question) = tokio::join!(call, answers(&bench, AnswerOwned::Once));
    assert_eq!(question.reads.as_ref().map(|file| file.as_str()), Some(name));
    ok(answer);
    assert_eq!(bench.waiting(), 0);
}

/// The list of the texts of agents on other PCs, as it lies on the disk; empty without one.
fn far_texts(bench: &Bench) -> String {
    std::fs::read_to_string(library(bench).join("far-scripts.txt")).unwrap_or_default()
}

fn library(bench: &Bench) -> std::path::PathBuf {
    bench.folder.path().join("app").join("library")
}

/// The call was made and its command refused nothing: that is told apart, in the answer itself.
fn ok((is_error, text): (bool, String)) {
    let answer = serde_json::from_str::<Value>(&text).unwrap_or_default();
    assert!(!is_error && answer.get("Ok").is_some(), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_undo_writes_at_once_whose_text_a_script_holds() {
    let bench = on_files();
    let (client, _host, _shown, _door) = far(&bench).await;
    let person = CallContext::local();
    let served = bench.commands.clone().served();
    let own = sw_api::sw_script_api::NewScriptOwned {
        name: MaxLen::new("mine".to_owned()).expect("short"),
        used_as: sw_api::sw_script_api::ScriptUse::Program,
        text: MaxLen::new("print(1);".to_owned()).expect("short"),
    };
    let script = served.scripts().create(&person, own).await.expect("made");
    let revision = served.scripts().get(&person, script).await.expect("there").info.revision;
    let edit = json!({ "script": script.0, "base": revision.0, "change": { "Whole": "print(2);" } });
    ok(ask(&client, "execute", "scripts.edit", edit).await);
    let [first, second] = ["print(1);", "print(2);"].map(|text| sw_script::known::TextHash::of(text).to_hex());
    let listed = far_texts(&bench);
    assert!(listed.contains(&second) && !listed.contains(&first), "{listed}");
    ok(ask(&client, "execute", "session.history.undo", json!({})).await);
    assert!(far_texts(&bench).contains(&first), "the script was theirs in between");
}

#[tokio::test(flavor = "multi_thread")]
async fn whose_text_a_script_holds_is_written_again_after_a_disk_that_refused() {
    let bench = on_files();
    let (client, _host, _shown, _door) = far(&bench).await;
    // a folder in the place of the file that is locked while the list changes
    let blocked = library(&bench).join("far-scripts.lock");
    std::fs::create_dir_all(&blocked).expect("made");
    let new = json!({ "script": { "name": "theirs", "used_as": "Program", "text": "print(1);" } });
    ok(ask(&client, "execute", "scripts.create", new).await);
    assert_eq!(far_texts(&bench), "", "the disk refused");
    std::fs::remove_dir(&blocked).expect("removed");
    ok(ask(&client, "query", "scripts.list", json!({})).await);
    assert!(far_texts(&bench).contains(&sw_script::known::TextHash::of("print(1);").to_hex()));
}

/// A full list makes the person's own scripts ask too. The person alone clears it, and it goes on with what is written then.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_list_is_cleared_by_the_person_alone() {
    let bench = on_files();
    let hash = |text: &str| sw_script::known::TextHash::of(text).to_hex();
    std::fs::create_dir_all(library(&bench)).expect("made");
    std::fs::write(library(&bench).join("far-scripts.txt"), format!("{}\nfull\n", hash("print(1);"))).expect("written");
    let (client, _host, _shown, _door) = far(&bench).await;
    let person = CallContext::local();
    let served = bench.commands.clone().served();
    let info = served.scripts().far_texts(&person).await.expect("the person may");
    assert_eq!((info.count.get(), info.is_full, info.is_unread), (1, true, false));

    for (tool, path) in [("query", "scripts.far_texts"), ("execute", "scripts.clear_far_texts")] {
        let (is_error, text) = ask(&client, tool, path, json!({})).await;
        let answer = serde_json::from_str::<Value>(&text).unwrap_or_default();
        assert!(is_error || answer.get("Ok").is_none(), "{path}: {text}");
    }
    assert!(far_texts(&bench).contains("full"), "the agent cleared nothing");

    served.scripts().clear_far_texts(&person).await.expect("the person may");
    assert_eq!(far_texts(&bench), "");
    let info = served.scripts().far_texts(&person).await.expect("the person may");
    assert_eq!((info.count.get(), info.is_full), (0, false));

    let new = json!({ "script": { "name": "theirs", "used_as": "Program", "text": "print(2);" } });
    ok(ask(&client, "execute", "scripts.create", new).await);
    let listed = far_texts(&bench);
    assert!(listed.contains(&hash("print(2);")) && !listed.contains("full"), "{listed}");
}

/// The description of the Smith chart of the network in `file`.
fn network(file: &str) -> Value {
    Spec::of_file(ChartKind::Smith, file).json()
}

/// An open chart of a file elsewhere is changed after a yes for that file, as it was opened.
#[tokio::test(flavor = "multi_thread")]
async fn an_open_chart_of_a_file_elsewhere_is_changed_after_a_yes() {
    let (bench, file) = bench();
    bench.commands.set_widget_kinds([CHART_VIEW.to_owned()]);
    let load = file.with_file_name("load.s1p");
    std::fs::write(&load, "# GHz S RI R 50\n1 0 0.5\n").expect("written");
    let chart = network(load.to_str().expect("UTF-8"));
    let (client, _host, _shown, _door) = far(&bench).await;
    let open = ask(&client, "execute", "charts.open", json!({ "chart": chart, "place": null }));
    let (answer, question) = tokio::join!(open, answers(&bench, AnswerOwned::Once));
    ok(answer);
    assert_eq!(question.reads.as_ref().map(|file| file.as_str()), load.to_str());
    // what the window does as it draws the tile
    let (tile, left) = bench.commands.chart_board().open_bare();
    tile.show(sw_chart_board::Shown { chart: left, read: None, problem: None });
    let set = ask(&client, "execute", "charts.set", json!({ "number": tile.number().0, "chart": chart }));
    let (answer, _question) = tokio::join!(set, answers(&bench, AnswerOwned::Once));
    ok(answer);
}

/// The person is told how large the file is before it is taken in; the agent learns that from no approval.
#[tokio::test(flavor = "multi_thread")]
async fn how_large_a_file_elsewhere_is_only_the_person_is_told() {
    let (bench, file) = bench();
    let mut settings = sw_settings::Settings::default();
    settings.data.ask_above = ww_si::Bytes::new(6);
    bench.commands.use_settings(sw_settings::project_keys::Base::new(settings, &[]));
    let (client, _host, _shown, _door) = far(&bench).await;
    let new = json!({
        "from": { "Disk": file.to_str().expect("UTF-8") }, "becomes": "File", "path": "files/run.csv", "conditions": [],
        "note": "", "replace": false,
    });
    let import = ask(&client, "execute", "data.import", json!({ "new": new }));
    let looks = async {
        until("the call waits for the person", || bench.waiting() == 1).await;
        let filter = json!({ "filter": { "actor": null, "pending": true } });
        let (is_error, told) = ask(&client, "query", "actors.approvals", filter).await;
        assert!(!is_error, "{told}");
        (told, answers(&bench, AnswerOwned::Once).await)
    };
    let ((is_error, answer), (told, question)) = tokio::join!(import, looks);
    assert!(!is_error, "{answer}");
    let says = question.says.as_str();
    assert!(says.contains("more than"), "{says}");
    assert!(told.contains("data.import") && !told.contains("more than"), "{told}");
}

/// What lies at a path is told neither by a refusal without a question nor by the lack of one.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn every_command_that_reads_asks_alike_whatever_lies_there() {
    let (bench, file) = bench();
    let home = file.parent().expect("a folder");
    let below = file.join("below.wwt");
    let missing = home.join("missing").join("below.wwt");
    let nowhere = home.join("nowhere.wwt");
    std::os::unix::fs::symlink(home.join("none"), &nowhere).expect("linked");
    let itself = home.join("itself.wwt");
    std::os::unix::fs::symlink(&itself, &itself).expect("linked");
    let (client, _host, _shown, _door) = far(&bench).await;
    let track = json!({ "run": { "record": vec![1; 16], "nonce": "1" }, "track": 1 });
    let calls = |path: &Path| {
        let path = path.to_str().expect("UTF-8").to_owned();
        let import = json!({
            "from": { "Disk": path }, "becomes": "File", "path": "files/run.csv", "conditions": [], "note": "", "replace": false,
        });
        [
            ("session.open", json!({ "path": path })),
            ("session.tapes.open_sound", json!({ "path": path, "start": null, "own_tape": false })),
            ("session.tapes.open_file", json!({ "path": path, "at": null, "spill": "Later" })),
            (
                "session.tapes.open_file_onto",
                json!({ "path": path, "track": track, "start": "Append", "spill": "Later" }),
            ),
            ("session.tapes.file_time", json!({ "path": path })),
            ("session.tapes.onto_tracks", json!({ "path": path })),
            ("layouts.import", json!({ "path": path })),
            ("data.preview_import", preview(Path::new(&path))),
            ("data.import", json!({ "new": import })),
            ("charts.read", json!({ "chart": chart(&path) })),
            ("charts.draw", json!({ "chart": chart(&path), "path": "line.svg" })),
            ("charts.open", json!({ "chart": network(&path), "place": null })),
            ("charts.set", json!({ "number": 1, "chart": network(&path) })),
        ]
    };
    assert_eq!(calls(&file).map(|(path, _)| path).len(), sw_script::effects::READING_FILES.len());
    for lies in [&file, &below, &missing, &nowhere, &itself] {
        for (path, args) in calls(lies) {
            assert!(sw_script::effects::READING_FILES.contains(&path), "{path}");
            let tool = if [
                "session.tapes.file_time",
                "session.tapes.onto_tracks",
                "data.preview_import",
                "charts.read",
            ]
            .contains(&path)
            {
                "query"
            } else {
                "execute"
            };
            let call = ask(&client, tool, path, args);
            let mut call = std::pin::pin!(call);
            let question = tokio::select! {
                (_, text) = &mut call => panic!("{path} {lies:?} did not ask: {text}"),
                question = answers(&bench, no()) => question,
            };
            let (_, text) = call.await;
            assert!(question.reads.is_some(), "{path} {lies:?}: {text}");
            resumed(&bench);
        }
    }
}
