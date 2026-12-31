//! Files of a project put in, read, changed, removed and taken out by the commands of the area `data` (DATA-2).

use crate::changes::Follower;
use crate::data::{answer_next, in_project, path, use_asks};
use crate::{AGENT, Bench};
use std::sync::{Arc, Mutex};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::AnswerOwned;
use sw_api::sw_data_api::{
    Data as _, DataError, DiskError, EntryChangeOwned, NewPartOwned, PartContentOwned, PartWanted, PathError, TakeOutOwned,
};
use sw_session_api::{ChangeKind, FilePathOwned, JobStateOwned, Project as _, Session as _};
use sw_settings::project_keys::Base;
use sw_settings::{DataAsk, Settings};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, ErrorKind};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Index};

pub(crate) const NOTES: &str = "files/notes.md";

pub(crate) fn part(to: &str, at: u64, content: &str, is_last: bool) -> NewPartOwned {
    NewPartOwned {
        path: path(to),
        at: Bytes::new(at),
        content: PartContentOwned::Text(MaxLen::new(content.to_owned()).expect("short")),
        is_last,
        replace: false,
        whole: None,
    }
}

pub(crate) async fn put(bench: &Bench, cx: &CallContext, to: &str, content: &str) {
    bench.served.data().put_file(cx, part(to, 0, content, true)).await.expect("put in");
}

pub(crate) async fn read(bench: &Bench, cx: &CallContext, from: &str) -> Result<String, CallError<DataError>> {
    let lines = PartWanted::LinesFrom { line: Index::new(0), lines: Count::new(100) };
    let part = bench.served.data().read_file(cx, in_project(from), lines).await?;
    match part.content {
        PartContentOwned::Text(text) => Ok(text.into_inner()),
        other => panic!("a text: {other:?}"),
    }
}

pub(crate) fn api_error<T: core::fmt::Debug>(answer: Result<T, CallError<DataError>>) -> DataError {
    match answer.expect_err("refused") {
        CallError::Api(error) => error,
        other => panic!("an error of the area: {other:?}"),
    }
}

pub(crate) fn take(entries: &[&str], to: &str, replace: bool) -> TakeOutOwned {
    TakeOutOwned {
        entries: MaxLen::new(entries.iter().map(|entry| in_project(entry)).collect()).expect("few"),
        to: FilePathOwned(MaxLen::new(to.to_owned()).expect("a short path")),
        format: None,
        replace,
    }
}

/// The projects folder, in which an agent may write.
pub(crate) fn projects(bench: &Bench) -> std::path::PathBuf {
    sw_paths::Folders::under(bench.root.path().to_owned()).projects()
}

#[tokio::test(start_paused = true)]
async fn a_file_put_in_by_parts_is_read_by_everyone_and_undone_in_one_step() {
    let bench = Bench::on_files();
    let (data, agent, person) = (bench.served.data(), Bench::agent(), Bench::person());
    let next = data.put_file(&agent, part(NOTES, 0, "# Notes\n", false)).await.expect("taken");
    assert_eq!(next.get(), 8);
    assert_eq!(api_error(read(&bench, &person, NOTES).await), DataError::Path { why: PathError::NothingThere });
    data.put_file(&agent, part(NOTES, 8, "more", true)).await.expect("whole");
    assert_eq!(read(&bench, &person, NOTES).await.expect("readable"), "# Notes\nmore");
    assert!(bench.served.session().current(&person).await.expect("a session").unsaved);

    let again = data.put_file(&person, part(NOTES, 0, "other", true)).await;
    assert_eq!(api_error(again), DataError::Path { why: PathError::Taken });
    let change = EntryChangeOwned {
        path: Some(path("files/old/notes.md")),
        note: None,
        conditions: None,
        limits: None,
    };
    data.set(&agent, path(NOTES), change).await.expect("moved");
    assert_eq!(read(&bench, &person, "files/old/notes.md").await.expect("readable"), "# Notes\nmore");
    data.remove(&agent, MaxLen::new(vec![path("files/old")]).expect("one")).await.expect("removed");
    assert_eq!(
        api_error(read(&bench, &person, "files/old/notes.md").await),
        DataError::Path { why: PathError::NothingThere }
    );
}

#[tokio::test(start_paused = true)]
async fn the_file_of_a_caller_that_went_is_given_up() {
    let bench = Bench::on_files();
    let data = bench.served.data();
    data.put_file(&Bench::agent(), part(NOTES, 0, "half", false)).await.expect("taken");
    bench.commands.actors().leave(AGENT);
    put(&bench, &Bench::person(), NOTES, "whole").await;
    assert_eq!(read(&bench, &Bench::person(), NOTES).await.expect("readable"), "whole");
}

#[tokio::test(start_paused = true)]
async fn a_large_file_of_an_agent_is_asked_for_once() {
    let bench = Bench::on_files();
    let mut settings = Settings::default();
    settings.data.ask_above = Bytes::new(6);
    bench.commands.use_settings(Base::new(settings, &[]));
    let (data, agent) = (bench.served.data(), Bench::agent());
    data.put_file(&agent, part(NOTES, 0, "1234", false)).await.expect("nobody is asked below the limit");
    let served = Arc::clone(&bench.served);
    let asked = tokio::spawn(async move { served.data().put_file(&Bench::agent(), part(NOTES, 4, "5678", false)).await });
    assert_eq!(answer_next(&bench, AnswerOwned::Once).await.0, "data.put_file");
    asked.await.expect("the task ends").expect("let");
    data.put_file(&agent, part(NOTES, 8, "9", true)).await.expect("nobody is asked again");
    assert_eq!(read(&bench, &agent, NOTES).await.expect("readable"), "123456789");
    // the person's own window asks before it sends one
    put(&bench, &Bench::person(), "files/theirs", "123456789").await;
}

#[tokio::test(start_paused = true)]
async fn no_file_goes_in_past_the_room_to_keep() {
    let bench = Bench::on_files();
    let person = Bench::person();
    let saved = crate::project::at(&bench.root.path().join("one.wwt"));
    bench.served.session().project().save_as(&person, saved).await.expect("saved");
    bench.commands.answer_disk_left(Count::new(0));
    let full = bench.served.data().put_file(&person, part(NOTES, 0, "text", true)).await;
    assert!(matches!(api_error(full), DataError::Disk { why: DiskError::NoRoom { .. } }));
    assert_eq!(api_error(read(&bench, &person, NOTES).await), DataError::Path { why: PathError::NothingThere });
}

#[tokio::test(start_paused = true)]
async fn an_agent_takes_files_out_and_a_file_there_stays_without_replace() {
    let bench = Bench::on_files();
    let (data, agent) = (bench.served.data(), Bench::agent());
    put(&bench, &agent, "files/a.txt", "new").await;
    put(&bench, &agent, "files/deep/b.txt", "b").await;
    let both = ["files/a.txt", "files/deep/b.txt"];
    let job = data.take_out(&agent, take(&both, "out", false)).await.expect("a job");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let text = |name: &str| std::fs::read_to_string(projects(&bench).join("out").join(name)).expect("written");
    assert_eq!((text("a.txt"), text("b.txt")), ("new".to_owned(), "b".to_owned()));

    std::fs::write(projects(&bench).join("out/a.txt"), "the person's").expect("written over");
    for (what, to) in [(&both[..], "out"), (&both[..1], "out"), (&both[..1], "out/a.txt")] {
        let there = data.take_out(&agent, take(what, to, false)).await;
        assert_eq!(api_error(there), DataError::Disk { why: DiskError::Exists }, "{to}");
        assert_eq!(text("a.txt"), "the person's");
    }
    let job = data.take_out(&agent, take(&both[..1], "out/a.txt", true)).await.expect("it says replace");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert_eq!(text("a.txt"), "new");
    let missing = data.take_out(&agent, take(&["files/no"], "out", false)).await;
    assert_eq!(api_error(missing), DataError::Path { why: PathError::NothingThere });
}

#[tokio::test(start_paused = true)]
async fn a_file_that_agents_follow_is_written_only_after_a_yes() {
    let bench = Bench::on_files();
    put(&bench, &Bench::agent(), "files/CLAUDE.md", "follow me").await;
    put(&bench, &Bench::agent(), "files/plain.txt", "text").await;
    std::fs::create_dir_all(projects(&bench).join("out")).expect("a folder");
    let call = async |(entry, to, file): (&'static str, &'static str, &str), answer: AnswerOwned| {
        let served = Arc::clone(&bench.served);
        let call = tokio::spawn(async move { served.data().take_out(&Bench::agent(), take(&[entry], to, false)).await });
        let (_, files) = answer_next(&bench, answer).await;
        assert!(files.iter().any(|shown| shown == file), "the question names it: {files:?}");
        call.await.expect("the task ends")
    };
    let (named, under_its_name) = (("files/plain.txt", "AGENTS.md", "AGENTS.md"), ("files/CLAUDE.md", "out", "out/CLAUDE.md"));
    for case in [named, under_its_name] {
        let job = call(case, AnswerOwned::Once).await.expect("let");
        assert_eq!(bench.ended(job).await, JobStateOwned::Done);
        std::fs::remove_file(projects(&bench).join(case.2)).expect("written");
    }
    let refused = call(named, AnswerOwned::Refuse { why: MaxLen::default() }).await;
    assert_eq!(refused.expect_err("denied").kind(), Some(ErrorKind::Denied));
    assert!(!projects(&bench).join(named.2).exists(), "nothing is written");
}

#[tokio::test(start_paused = true)]
async fn an_agent_removes_its_own_file_unasked_and_asks_for_the_persons() {
    let bench = Bench::on_files();
    use_asks(&bench, &[DataAsk::Remove], false);
    put(&bench, &Bench::agent(), "files/own/a", "a").await;
    put(&bench, &Bench::person(), "files/theirs/b", "b").await;
    let remove = |at: &'static str| {
        let served = Arc::clone(&bench.served);
        let paths = MaxLen::new(vec![path(at)]).expect("one");
        async move { served.data().remove(&Bench::agent(), paths).await }
    };
    remove("files/own").await.expect("nobody is asked");
    let call = tokio::spawn(remove("files/theirs"));
    assert_eq!(answer_next(&bench, AnswerOwned::Once).await.0, "data.remove");
    call.await.expect("the task ends").expect("let");
}

#[tokio::test(start_paused = true)]
async fn the_person_opens_a_copy_outside_that_goes_as_the_project_closes() {
    let bench = Bench::on_files();
    let opened = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&opened);
    bench.commands.use_opener(move |file| {
        seen.lock().expect("no panic").push(file.to_owned());
        Ok(())
    });
    let (data, person) = (bench.served.data(), Bench::person());
    put(&bench, &person, "files/a.txt", "text").await;
    put(&bench, &person, "files/a.sh", "echo").await;
    let script = data.open_outside(&person, in_project("files/a.sh")).await;
    assert_eq!(api_error(script), DataError::Disk { why: DiskError::NotOpened });
    let agents = data.open_outside(&Bench::agent(), in_project("files/a.txt")).await;
    assert_eq!(agents.expect_err("refused").kind(), Some(ErrorKind::Denied));
    data.open_outside(&person, in_project("files/a.txt")).await.expect("opened");
    let files = opened.lock().expect("no panic").clone();
    let [copy] = files.as_slice() else {
        panic!("one file is opened: {files:?}")
    };
    assert_eq!(std::fs::read_to_string(copy).expect("readable"), "text");
    bench.served.session().project().discard_and_close(&person).await.expect("closed");
    assert!(!copy.exists());
}

/// The last project closes to an empty one in the same session: what lists its data reads again.
#[tokio::test(start_paused = true)]
async fn a_closed_project_tells_that_its_data_is_gone() {
    let bench = Bench::new();
    let cx = Bench::person();
    put(&bench, &cx, NOTES, "one").await;
    let mut follower = Follower::on(&bench, &cx).await;
    bench.served.session().project().discard_and_close(&cx).await.expect("discarded");
    assert!(read(&bench, &cx, NOTES).await.is_err(), "it went with the project");
    assert!(follower.seen().contains(&ChangeKind::Data));
}
