//! The files of this PC that an agent of another PC reads: outside the app's folders the person is asked first (AI-32).

use crate::reach::{ask, ended, far, named_script, on_files, saved};
use crate::{Bench, Client, until};
use serde_json::{Value, json};
use std::path::Path;
use sw_actors::Connection;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{AnswerOwned, ApprovalOwned, KeepsOwned};
use sw_api::sw_session_api::{AlignmentOwned, Project as _, ProjectPathOwned, Session as _};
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
