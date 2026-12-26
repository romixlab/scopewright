//! Texts taken in as tables by `data.preview_import` and `data.import` (DATA-6), and who gets the imports of the windows
//! (DATA-15).

use crate::data::answer_next;
use crate::project::reach;
use crate::sound::path as file;
use crate::{AGENT, Bench};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{AnswerOwned, DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{
    Data as _, DataError, DiskError, ImportAsOwned, ImportFromOwned, NewImportOwned, PartContentOwned, PartWanted, PathError, RowPick,
    RowQueryOwned, TableError,
};
use sw_data::import::Importer;
use sw_session_api::{FilePathOwned, JobId, JobStateOwned, Jobs as _, Project as _, Session as _};
use sw_session_host::{HeldTasks, Tasks};
use sw_settings::Settings;
use sw_settings::project_keys::Base;
use wire_weaver::call::{CallError, ErrorKind};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Index};

const TABLE: &str = "level;gain\n1,5;2\n2,5;3\n";

/// A bench whose imports are read in place, on a disk with room.
fn bench() -> Bench {
    bench_on(Arc::new(crate::TokioTasks))
}

/// [bench], whose work runs on `tasks`.
fn bench_on(tasks: Arc<dyn Tasks>) -> Bench {
    let bench = Bench::on_files_on(tasks);
    bench.commands.use_importer(Importer::in_place());
    bench.commands.answer_disk_left(Count::new(u64::MAX));
    bench
}

fn at() -> DataPathOwned {
    DataPathOwned(MaxLen::new("data/lab/gain".to_owned()).expect("a short path"))
}

fn text(text: &str) -> ImportFromOwned {
    ImportFromOwned::Text(MaxLen::new(text.to_owned()).expect("a short text"))
}

fn new(from: ImportFromOwned) -> NewImportOwned {
    NewImportOwned {
        from,
        becomes: ImportAsOwned::Table(None),
        path: at(),
        conditions: MaxLen::default(),
        note: MaxLen::default(),
        replace: false,
    }
}

/// How many rows the table has, for the person.
async fn rows(bench: &Bench) -> Option<usize> {
    let query = RowQueryOwned {
        at: DataRefOwned { place: DataPlaceOwned::Project, path: at() },
        columns: MaxLen::default(),
        from: Index::new(0),
        to: None,
        pick: RowPick::Every,
    };
    let page = bench.served.data().rows(&Bench::person(), query).await.ok()?;
    Some(page.rows.len())
}

async fn job(bench: &Bench, cx: &CallContext, new: NewImportOwned) -> Result<JobId, CallError<DataError>> {
    bench.served.data().import(cx, new).await
}

fn disk_error(why: DiskError) -> DataError {
    DataError::Disk { why }
}

#[tokio::test(start_paused = true)]
async fn an_agent_takes_a_pasted_text_in_as_the_preview_shows_it() {
    let bench = bench();
    let cx = Bench::agent();
    let preview = bench.served.data().preview_import(&cx, text(TABLE), None).await.expect("a table");
    assert_eq!((preview.rows.len(), preview.choices.columns.len()), (2, 2));
    let becomes = ImportAsOwned::Table(Some(preview.choices));
    let id = job(&bench, &cx, NewImportOwned { becomes, ..new(text(TABLE)) }).await.expect("begun");
    assert_eq!(bench.ended(id).await, JobStateOwned::Done);
    assert_eq!(rows(&bench).await, Some(2));
    let info = bench.served.session().jobs().one(&cx, id).await.expect("listed");
    assert_eq!((info.path.as_str(), info.actor), ("data.import", Bench::agent_id()));
}

#[tokio::test(start_paused = true)]
async fn a_path_in_use_is_refused_before_a_job_begins() {
    let bench = bench();
    let cx = Bench::person();
    let first = job(&bench, &cx, new(text(TABLE))).await.expect("begun");
    bench.ended(first).await;
    let again = job(&bench, &cx, new(text(TABLE))).await.expect_err("refused");
    assert_eq!(again.api(), Some(&DataError::Path { why: PathError::Taken }));
    let over = NewImportOwned { replace: true, ..new(text("a;b\n1;2\n")) };
    let over = job(&bench, &cx, over).await.expect("begun");
    assert_eq!(bench.ended(over).await, JobStateOwned::Done);
    assert_eq!(rows(&bench).await, Some(1));
}

#[tokio::test(start_paused = true)]
async fn an_agent_confined_to_its_folders_imports_from_the_imports_folder_alone() {
    let bench = bench();
    let cx = Bench::agent();
    let outside = bench.root.path().join("run.csv");
    std::fs::write(&outside, TABLE).expect("written");
    let outside = outside.to_str().expect("text").to_owned();
    for given in [outside.as_str(), "../run.csv"] {
        let from = || ImportFromOwned::Disk(file(given));
        bench
            .served
            .data()
            .preview_import(&cx, from(), None)
            .await
            .expect("agents read anywhere by default");
        reach(&bench, (false, true));
        let preview = bench.served.data().preview_import(&cx, from(), None).await.expect_err("refused");
        assert_eq!(preview.api(), Some(&disk_error(DiskError::Refused)), "{given}");
        let import = job(&bench, &cx, new(from())).await.expect_err("refused");
        assert_eq!(import.api(), Some(&disk_error(DiskError::Refused)), "{given}");
        reach(&bench, (true, true));
    }
    reach(&bench, (false, true));
    let folder = bench.root.path().join("imports");
    std::fs::create_dir_all(&folder).expect("the folder");
    std::fs::write(folder.join("run.csv"), TABLE).expect("written");
    let id = job(&bench, &cx, new(ImportFromOwned::Disk(file("run.csv")))).await.expect("begun");
    assert_eq!(bench.ended(id).await, JobStateOwned::Done);
    let missing = job(&bench, &cx, new(ImportFromOwned::Disk(file("none.csv")))).await.expect_err("refused");
    assert_eq!(missing.api(), Some(&disk_error(DiskError::NotFound)));
}

#[tokio::test(start_paused = true)]
async fn an_import_leaves_the_disk_what_the_setting_keeps_free() {
    let bench = bench();
    // in memory it takes no disk
    let saved = crate::project::at(&bench.root.path().join("one.wwt"));
    bench.served.session().project().save_as(&Bench::person(), saved).await.expect("saved");
    bench.commands.answer_disk_left(Count::new(1 << 20));
    let id = job(&bench, &Bench::person(), new(text(TABLE))).await.expect("begun");
    let state = bench.ended(id).await;
    assert!(matches!(state, JobStateOwned::Failed { .. }), "{state:?}");
    assert_eq!(rows(&bench).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_session_that_drops_its_oldest_takes_no_table_in() {
    let bench = Bench::in_memory_within(crate::memory::dropping(1 << 20));
    let refused = job(&bench, &Bench::person(), new(text(TABLE))).await.expect_err("refused");
    assert_eq!(refused.api(), Some(&DataError::Path { why: PathError::Dropping }));
}

#[tokio::test(start_paused = true)]
async fn what_this_version_does_not_take_in_is_said() {
    let bench = bench();
    let kept = DataPathOwned(MaxLen::new("files/run.csv".to_owned()).expect("a short path"));
    let refused = job(&bench, &Bench::person(), new(ImportFromOwned::Kept(kept))).await.expect_err("refused");
    assert_eq!(refused.kind(), Some(ErrorKind::Unimplemented), "{refused}");
}

/// `from` taken in as it is, at `files/run.csv`.
fn as_file(from: ImportFromOwned) -> NewImportOwned {
    NewImportOwned {
        becomes: ImportAsOwned::File,
        path: DataPathOwned(MaxLen::new("files/run.csv".to_owned()).expect("a short path")),
        ..new(from)
    }
}

/// The text of `files/run.csv`, for the person.
async fn kept(bench: &Bench) -> Option<String> {
    let at = DataRefOwned { place: DataPlaceOwned::Project, path: as_file(text("")).path };
    let part = bench
        .served
        .data()
        .read_file(&Bench::person(), at, PartWanted::BytesFrom(Bytes::new(0)))
        .await
        .ok()?;
    match part.content {
        PartContentOwned::Bytes(bytes) => String::from_utf8(bytes.to_vec()).ok(),
        other => panic!("bytes: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_keeps_a_file_as_it_is() {
    let bench = bench();
    let cx = Bench::agent();
    let noted = NewImportOwned {
        note: MaxLen::new("a note".to_owned()).expect("short"),
        ..as_file(text(TABLE))
    };
    let refused = job(&bench, &cx, noted).await.expect_err("a file has no note");
    assert_eq!(refused.api(), Some(&DataError::Table { why: TableError::OtherKind }));
    let id = job(&bench, &cx, as_file(text(TABLE))).await.expect("begun");
    assert_eq!(bench.ended(id).await, JobStateOwned::Done);
    assert_eq!(kept(&bench).await.as_deref(), Some(TABLE));
    let again = job(&bench, &cx, as_file(text("other"))).await.expect_err("refused");
    assert_eq!(again.api(), Some(&DataError::Path { why: PathError::Taken }));
    assert_eq!(kept(&bench).await.as_deref(), Some(TABLE));
}

#[tokio::test(start_paused = true)]
async fn a_large_file_on_disk_is_asked_for_before_an_agent_takes_it_in() {
    let bench = bench();
    let mut settings = Settings::default();
    settings.data.ask_above = Bytes::new(6);
    bench.commands.use_settings(Base::new(settings, &[]));
    let folder = sw_paths::Folders::under(bench.root.path().to_owned()).imports();
    std::fs::create_dir_all(&folder).expect("a folder");
    let disk = |name: &str, content: &str| {
        std::fs::write(folder.join(name), content).expect("written");
        ImportFromOwned::Disk(FilePathOwned(MaxLen::new(name.to_owned()).expect("a short path")))
    };
    let large = as_file(disk("large", "1234567"));
    let served = Arc::clone(&bench.served);
    let call = tokio::spawn(async move { served.data().import(&Bench::agent(), large).await });
    assert_eq!(answer_next(&bench, AnswerOwned::Once).await.0, "data.import");
    let id = call.await.expect("the task ends").expect("let");
    assert_eq!(bench.ended(id).await, JobStateOwned::Done);
    let small = NewImportOwned { replace: true, ..as_file(disk("small", "123456")) };
    let id = job(&bench, &Bench::agent(), small).await.expect("nobody is asked");
    assert_eq!(bench.ended(id).await, JobStateOwned::Done);
    assert_eq!(kept(&bench).await.as_deref(), Some("123456"));
}

/// Such an import may give a file to a program with the network, so only the person at the app holds one.
#[tokio::test(start_paused = true)]
async fn only_the_person_gets_the_imports_of_a_window() {
    let bench = bench();
    bench.commands.imports().map(|_imports| ()).expect("the person at the app");
    let agents = bench.commands.on(ConnectionId(AGENT.0)).imports().map(|_imports| ());
    assert_eq!(agents.expect_err("an agent").kind(), ErrorKind::Denied);
    let nobody = bench.commands.on(ConnectionId(77)).imports().map(|_imports| ());
    assert_eq!(nobody.expect_err("nobody").kind(), ErrorKind::Denied);
}

/// Each preview and import has a process of its own, so an agent has only so many at once, and the person always a part.
#[tokio::test(start_paused = true)]
async fn an_agent_has_only_so_many_imports_at_once() {
    let tasks = Arc::new(HeldTasks::new("sw-import", Arc::new(crate::TokioTasks)));
    let bench = bench_on(tasks.clone());
    let cx = Bench::agent();
    let mut begun = Vec::new();
    let refused = loop {
        match job(&bench, &cx, new(text(TABLE))).await {
            Ok(id) => begun.push(id),
            Err(error) => break error,
        }
        assert!(begun.len() < 32, "no limit");
    };
    assert_eq!((begun.len(), refused.kind()), (4, Some(ErrorKind::Unavailable)));
    let preview = bench.served.data().preview_import(&cx, text(TABLE), None).await.expect_err("it counts too");
    assert_eq!(preview.kind(), Some(ErrorKind::Unavailable));
    let person = Bench::person();
    bench.served.data().preview_import(&person, text(TABLE), None).await.expect("a place is left");
    tasks.take().expect("an import waits").await;
    bench.served.data().preview_import(&cx, text(TABLE), None).await.expect("one that ended makes room");
}

/// A call that is hung up ends its preview, and gives its place back.
#[tokio::test(start_paused = true)]
async fn a_preview_nobody_waits_for_gives_its_place_back() {
    let tasks = Arc::new(HeldTasks::new("sw-import-look", Arc::new(crate::TokioTasks)));
    let bench = bench_on(tasks.clone());
    let cx = Bench::agent();
    for _ in 0..8 {
        let data = bench.served.data();
        let mut call = Box::pin(data.preview_import(&cx, text(TABLE), None));
        assert!(futures_lite::future::poll_once(&mut call).await.is_none(), "it waits for its work");
        drop(call);
        tasks.take().expect("the work of the preview").await;
    }
}
