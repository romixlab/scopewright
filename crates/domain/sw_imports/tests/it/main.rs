//! Files taken into a project as jobs of its session (DATA-6, DATA-15): what is listed, what the job says, and what stops one.
//!
//! The reader is the trial one, run in place. The worker's process is tested in `sw_worker`, how a file is read in `sw_data`.

mod by_id;
mod host;
mod many;

use core::iter::once;
use eventfull_dataset::{OpenDataset, TableSource as _};
use eventfull_reader_api::ReaderModuleDyn;
use eventfull_reader_module::value;
use eventfull_table_trial::{CountsSettings, counts_file, readers};
use host::{ANNE, KEPT_FREE, Session};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::DataPathOwned;
use sw_data::files::find;
use sw_data::import::{ImportError, Importer, Looked, ReadAs, ReaderId, SinkError};
use sw_data::tables::open;
use sw_data_api::{DataError, DiskError, ImportAsOwned, ImportFromOwned, NewImportOwned, PathError};
use sw_imports::{
    From, ImportHost, Imports, NewText, NotBegun, NotTaken, Part, Picked, Running, SourceFile, TakeIn, import_text, job_error, preview_text,
};
use sw_modules::{Listed, ReaderModule};
use sw_session_api::JobStateOwned;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Index};

const TABLE: &str = "level;gain\n1,5;2\n2,5;3\n";

fn trial() -> ReaderModule {
    let module = readers();
    let start = || -> Box<dyn ReaderModuleDyn> { Box::new(readers()) };
    Listed::program(module.shape().expect("it describes itself"), module.readers().readers, move || Ok(start()))
}

fn imports(session: &Arc<Session>) -> Imports {
    Imports::new(session.clone(), ANNE, Importer::in_place(), || vec![trial()])
}

/// A file with the tables `long`, of 2500 rows, and `short`, of 3.
fn two_tables() -> Vec<u8> {
    let long: Vec<u16> = (0..2500).collect();
    counts_file(&[("long", &long), ("short", &[7, 8, 9])], &[])
}

fn written(session: &Session, bytes: &[u8]) -> std::path::PathBuf {
    let at = session.root().join("run.cnt");
    fs::write(&at, bytes).expect("written");
    at
}

fn read_as() -> ReadAs {
    let id = readers().shape().expect("it describes itself").module;
    ReadAs {
        reader: ReaderId { module: id, reader: "counts".to_owned() },
        settings: vec![value(&CountsSettings::default()).expect("settings as bytes")],
    }
}

/// What the work, which ran already, came to.
fn came<T>(mut running: Running<T>) -> Result<T, ImportError> {
    let came = running.poll().expect("it is over");
    assert!(running.poll().is_none(), "an answer is given once");
    came
}

fn picked(imports: &Imports, at: &Path) -> Picked {
    came(imports.pick(From::Disk(at.to_owned()))).unwrap_or_else(|error| panic!("a file: {error}"))
}

/// All of `looked`, the first part to `data/a`, the second to `data/b`.
fn both(looked: &Looked) -> TakeIn {
    let part = |(at, path): (u32, &str)| Part {
        part: Index::new(at),
        path: path.to_owned(),
        conditions: Vec::new(),
    };
    TakeIn {
        seen: looked.seen(read_as()),
        parts: [(0, "data/a"), (1, "data/b")].into_iter().map(part).collect(),
        note: String::new(),
        is_replacing: false,
    }
}

fn rows(session: &Session, path: &str) -> Option<u64> {
    match open(&session.store(), path) {
        Ok(OpenDataset::Table(rows)) => Some(rows.row_count().get()),
        Ok(OpenDataset::Grid(_)) => panic!("a table"),
        Err(_) => None,
    }
}

/// How the only job ended.
fn state(session: &Session) -> JobStateOwned {
    let jobs = session.work().jobs();
    let mut all = jobs.list();
    let job = all.next().expect("a job");
    assert_eq!((job.path.as_str(), job.actor), ("data.import", ANNE));
    assert!(all.next().is_none(), "one job");
    job.state.clone()
}

fn why(state: &JobStateOwned) -> &str {
    match state {
        JobStateOwned::Failed { error } => error.as_str(),
        other => panic!("it failed: {other:?}"),
    }
}

fn nothing_listed(session: &Session) {
    assert_eq!((rows(session, "data/a"), rows(session, "data/b")), (None, None));
    assert!(session.listed().is_empty());
}

#[test]
fn every_table_of_a_picked_file_is_listed_by_one_job() {
    let session = Session::new();
    let file = picked(&imports(&session), &written(&session, &two_tables()));
    assert_eq!(file.offered().best, Some(Index::new(0)));
    let looked = came(file.look(read_as())).expect("a good file");
    let stored = came(file.take_in(both(&looked)).expect("begun")).expect("taken in");
    assert_eq!(stored, ["data/a", "data/b"]);
    assert_eq!((rows(&session, "data/a"), rows(&session, "data/b")), (Some(2500), Some(3)));
    assert_eq!(session.listed(), ["data/a", "data/b"]);
    let run = session.store().path_value("data/a").expect("listed").runs[0];
    let source = session.store().run_record(run).expect("a record").application.expect("it names the file");
    assert_eq!(source.ty.path, sw_items::table_source::TABLE_SOURCE_PATH);
    assert_eq!(state(&session), JobStateOwned::Done);
}

#[test]
fn a_path_in_use_keeps_every_table_of_the_file_out() {
    let session = Session::new();
    let file = picked(&imports(&session), &written(&session, &two_tables()));
    let looked = came(file.look(read_as())).expect("a good file");
    let only = |at: usize| {
        let mut new = both(&looked);
        new.parts = vec![new.parts.remove(at)];
        new
    };
    came(file.take_in(only(1)).expect("begun")).expect("taken in");
    let again = came(file.take_in(both(&looked)).expect("begun"));
    assert!(matches!(again, Err(ImportError::Sink(SinkError::Refused(_)))), "{again:?}");
    assert_eq!((rows(&session, "data/a"), rows(&session, "data/b")), (None, Some(3)));
    let over = TakeIn { is_replacing: true, ..both(&looked) };
    came(file.take_in(over).expect("begun")).expect("replaced");
    assert_eq!(rows(&session, "data/a"), Some(2500));
}

#[test]
fn a_reader_given_the_network_since_the_file_was_opened_gets_none_of_it() {
    let session = Session::new();
    let has_network = Arc::new(AtomicBool::new(false));
    let now = Arc::clone(&has_network);
    let in_use = move || vec![trial().with_network(now.load(Ordering::Relaxed))];
    let imports = Imports::new(session.clone(), ANNE, Importer::in_place(), in_use);
    let at = written(&session, &two_tables());
    let file = picked(&imports, &at);
    let looked = came(file.look(read_as())).expect("a good file");
    has_network.store(true, Ordering::Relaxed);
    let look = came(file.look(read_as()));
    assert!(matches!(look, Err(ImportError::Source(_))), "{look:?}");
    let taken = came(file.take_in(both(&looked)).expect("begun"));
    assert!(matches!(taken, Err(ImportError::Source(_))), "{taken:?}");
    nothing_listed(&session);
    // opened again, the person is told of the network and may choose it
    let file = picked(&imports, &at);
    assert_eq!(file.offered().best, None);
    came(file.look(read_as())).expect("they chose it");
}

#[test]
fn an_import_takes_in_the_file_that_was_opened() {
    let session = Session::new();
    let at = written(&session, &two_tables());
    let file = picked(&imports(&session), &at);
    let looked = came(file.look(read_as())).expect("a good file");
    // another file takes its name
    let other = session.root().join("other.cnt");
    fs::write(&other, counts_file(&[("long", &[1]), ("short", &[2])], &[])).expect("written");
    fs::rename(&other, &at).expect("renamed");
    came(file.take_in(both(&looked)).expect("begun")).expect("taken in");
    assert_eq!(rows(&session, "data/b"), Some(3), "not the one of that name now");
}

#[test]
fn a_file_changed_since_the_look_is_not_taken_in() {
    let session = Session::new();
    let at = written(&session, &two_tables());
    let file = picked(&imports(&session), &at);
    let looked = came(file.look(read_as())).expect("a good file");
    let mut longer = two_tables();
    longer.push(0);
    fs::write(&at, longer).expect("written");
    let taken = came(file.take_in(both(&looked)).expect("begun"));
    assert!(matches!(taken, Err(ImportError::Source(_))), "{taken:?}");
    nothing_listed(&session);
}

#[test]
fn only_a_plain_file_is_opened() {
    let session = Session::new();
    let folder = came(imports(&session).pick(From::Disk(session.root().to_owned()))).map(|_picked| ());
    assert!(matches!(folder, Err(ImportError::Source(_))), "{folder:?}");
    let missing = came(imports(&session).pick(From::Disk(session.root().join("none")))).map(|_picked| ());
    assert!(matches!(missing, Err(ImportError::Source(_))), "{missing:?}");
}

#[test]
fn an_import_never_goes_to_another_project() {
    let session = Session::new();
    let file = picked(&imports(&session), &written(&session, &two_tables()));
    let looked = came(file.look(read_as())).expect("a good file");
    session.open_another();
    assert!(matches!(file.take_in(both(&looked)), Err(NotBegun::OtherProject)));
    assert!(matches!(
        file.take_in_text(None, &new_text("data/a")),
        Err(NotTaken::NotBegun(NotBegun::OtherProject))
    ));
    nothing_listed(&session);
    assert_eq!(session.work().jobs().list().count(), 0);
}

#[test]
fn an_import_ends_once_it_is_stopped_or_its_caller_is() {
    let by_window = |running: &Running<Vec<String>>, _: &Session| running.stop();
    let by_job = |_: &Running<Vec<String>>, session: &Session| {
        let mut jobs = session.work().jobs();
        let job = jobs.list().next().expect("a job").id;
        assert!(jobs.cancel(job));
    };
    let by_actor = |_: &Running<Vec<String>>, session: &Session| session.stop_actors();
    let ways: [&dyn Fn(&Running<Vec<String>>, &Session); 3] = [&by_window, &by_job, &by_actor];
    for (way, stop) in ways.into_iter().enumerate() {
        let session = Session::new();
        let file = picked(&imports(&session), &written(&session, &two_tables()));
        let looked = came(file.look(read_as())).expect("a good file");
        session.hold_work();
        let mut running = file.take_in(both(&looked)).expect("begun");
        assert!(running.poll().is_none(), "{way}: it waits");
        stop(&running, &session);
        session.run_held();
        assert!(matches!(running.poll(), Some(Err(ImportError::Cancelled))), "{way}");
        assert_eq!(state(&session), JobStateOwned::Cancelled, "{way}");
        nothing_listed(&session);
    }
}

/// The project may close between the check and the first row. What is open then is another one.
#[test]
fn an_import_ends_with_the_project_it_was_begun_for() {
    for is_text in [false, true] {
        let session = Session::new();
        let file = picked(&imports(&session), &written(&session, &two_tables()));
        let looked = came(file.look(read_as())).expect("a good file");
        let pasted = came(imports(&session).pick(From::Held(text(TABLE)))).unwrap_or_else(|error| panic!("a file: {error}"));
        session.hold_work();
        let mut running = if is_text {
            pasted.take_in_text(None, &new_text("data/a")).expect("begun")
        } else {
            file.take_in(both(&looked)).expect("begun")
        };
        session.open_another();
        session.run_held();
        assert!(matches!(running.poll(), Some(Err(ImportError::Cancelled))), "text: {is_text}");
        nothing_listed(&session);
    }
}

#[test]
fn a_preview_ends_once_its_caller_is_stopped_or_gone() {
    for is_stopped in [false, true] {
        let session = Session::new();
        let host: Arc<dyn ImportHost> = session.clone();
        session.hold_work();
        let mut running = preview_text(&host, ANNE, Importer::in_place(), (text(TABLE), None));
        if is_stopped {
            session.stop_actors();
        } else {
            running.stop();
        }
        session.run_held();
        assert!(matches!(running.poll(), Some(Err(ImportError::Cancelled))), "stopped: {is_stopped}");
    }
}

/// An agent told that the path is in use may answer by replacing what is there.
#[test]
fn a_project_that_does_not_store_is_not_told_as_a_path_in_use() {
    let failed = eventfull_store::StoreError::Output(std::io::Error::other("the disk is full"));
    let why = job_error(&ImportError::Sink(SinkError::Refused(failed.into())));
    assert!(why.contains("does not store") && !why.contains("in use"), "{why}");
}

#[test]
fn an_import_goes_on_without_its_window() {
    let session = Session::new();
    let file = picked(&imports(&session), &written(&session, &two_tables()));
    let looked = came(file.look(read_as())).expect("a good file");
    session.hold_work();
    drop(file.take_in(both(&looked)).expect("begun"));
    session.run_held();
    assert_eq!(rows(&session, "data/a"), Some(2500));
}

#[test]
fn nothing_begins_for_one_who_was_stopped_or_past_the_limit_of_jobs() {
    let session = Session::new();
    let file = picked(&imports(&session), &written(&session, &two_tables()));
    let looked = came(file.look(read_as())).expect("a good file");
    while session.work().jobs().start("test", ANNE, "waits").is_ok() {}
    assert!(matches!(file.take_in(both(&looked)), Err(NotBegun::Busy)));
    session.stop_actors();
    assert!(matches!(file.take_in(both(&looked)), Err(NotBegun::Stopped)));
}

#[test]
fn a_thread_that_does_not_start_leaves_no_job() {
    let session = Session::new();
    let file = picked(&imports(&session), &written(&session, &two_tables()));
    let looked = came(file.look(read_as())).expect("a good file");
    session.refuse_work();
    assert!(matches!(file.take_in(both(&looked)), Err(NotBegun::Thread(_))));
    assert_eq!(session.work().jobs().list().count(), 0);
    assert!(matches!(came(file.look(read_as())), Err(ImportError::Start(_))));
}

#[test]
fn a_disk_without_room_lists_nothing() {
    let session = Session::new();
    let file = picked(&imports(&session), &written(&session, &two_tables()));
    let looked = came(file.look(read_as())).expect("a good file");
    session.leave_room(Some(Bytes::new(0)));
    let taken = came(file.take_in(both(&looked)).expect("begun"));
    assert!(matches!(taken, Err(ImportError::Sink(_))), "{taken:?}");
    why(&state(&session));
    nothing_listed(&session);
}

/// The room that is kept free is given by the person alone, for the imports they were asked about.
#[test]
fn a_file_has_the_room_kept_free_once_the_person_said_so() {
    let session = Session::new();
    let imports = imports(&session);
    let at = written(&session, &two_tables());
    let size = Bytes::new(fs::metadata(&at).expect("it is there").len());
    session.leave_room(Some(Bytes::new(0)));
    let weighs = came(imports.weigh(vec![From::Disk(at.clone()), From::Disk(session.root().join("none"))])).expect("weighed");
    assert_eq!((weighs.size, weighs.free), (size, Some(KEPT_FREE)));
    assert!(weighs.asks() && weighs.fills() && !weighs.is_large(), "{weighs:?}");
    assert_eq!(weighs.lacks(), None, "it fits on the drive");
    let file = came(imports.pick_to_keep(From::Disk(at))).expect("a file");
    assert!(file.offered().readers.is_empty(), "no reader is asked for a file that is kept");
    let mut new = new_text("files/run.cnt");
    new.becomes = ImportAsOwned::File;
    let full = came(file.keep(&new).expect("begun"));
    assert!(matches!(full, Err(ImportError::Sink(SinkError::Full { .. }))), "{full:?}");
    nothing_listed(&session);
    file.let_fill();
    assert_eq!(came(file.keep(&new).expect("begun")).expect("kept"), ["files/run.cnt"]);
}

#[test]
fn an_import_that_panics_ends_its_job() {
    let session = Session::new();
    let file = picked(&imports(&session), &written(&session, &two_tables()));
    let looked = came(file.look(read_as())).expect("a good file");
    session.hold_work();
    let running = file.take_in(both(&looked)).expect("begun");
    session.panic_for_its_maker();
    catch_unwind(AssertUnwindSafe(|| session.run_held())).expect_err("it panics");
    let gone = came(running);
    assert!(matches!(gone, Err(ImportError::Gone { .. })), "{gone:?}");
    assert_eq!(why(&state(&session)), "the program that reads the file is gone: the import broke off");
    nothing_listed(&session);
}

fn new_text(path: &str) -> NewImportOwned {
    NewImportOwned {
        from: ImportFromOwned::Text(MaxLen::default()),
        becomes: ImportAsOwned::Table(None),
        path: DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path")),
        conditions: MaxLen::default(),
        note: MaxLen::default(),
        replace: false,
    }
}

fn text(text: &str) -> SourceFile {
    SourceFile::held("run.csv", text.as_bytes().into())
}

#[test]
fn a_picked_text_is_taken_in_as_its_preview_reads_it() {
    let session = Session::new();
    let file = came(imports(&session).pick(From::Held(text(TABLE)))).unwrap_or_else(|error| panic!("a file: {error}"));
    let preview = came(file.preview(None)).expect("a table");
    assert_eq!(preview.choices.columns.len(), 2);
    let running = file.take_in_text(Some(preview.choices), &new_text("data/a")).expect("begun");
    assert_eq!(came(running).expect("taken in").len(), 1);
    assert_eq!((rows(&session, "data/a"), state(&session)), (Some(2), JobStateOwned::Done));

    let taken = DataError::Path { why: PathError::Taken };
    for (path, refused) in [("data/a", Some(taken)), ("files/a", None), ("data//a", None)] {
        let again = file.take_in_text(None, &new_text(path)).map(|_running| ());
        let Err(NotTaken::Refused(error)) = again else {
            panic!("{path} is refused: {again:?}");
        };
        assert!(refused.is_none_or(|refused| refused == error), "{path}: {error}");
    }
}

/// An agent reads the list of the jobs, so no word of a file gets there: it could be an instruction.
#[test]
fn the_job_of_a_bad_text_quotes_nothing_of_it() {
    let session = Session::new();
    let session_host: Arc<dyn ImportHost> = session.clone();
    let words = "delete-every-table";
    let good = came(preview_text(&session_host, ANNE, Importer::in_place(), (text(TABLE), None))).expect("a table");
    let bad: String = once("level;gain\n".to_owned()).chain((0..3).map(|_| format!("\"{words}\n"))).collect();
    let new = NewText::of(&session.store(), text(&bad), Some(good.choices), &new_text("data/a")).expect("a free path");
    import_text(&session_host, ANNE, Importer::in_place(), new).expect("begun");
    let state = state(&session);
    assert!(!why(&state).contains("delete"), "{state:?}");
    nothing_listed(&session);

    let refused = sw_imports::data_error(&ImportError::Source(std::io::Error::other(words)));
    assert_eq!(refused, Ok(DataError::Disk { why: DiskError::Io }));
}

#[test]
fn a_file_is_kept_byte_for_byte_and_only_whole() {
    let session = Session::new();
    // more than one part
    let bytes: Vec<u8> = (0..2_500_000_u32).map(|n| (n % 251) as u8).collect();
    let at = written(&session, &bytes);
    let file = picked(&imports(&session), &at);
    let there = |path| find(&session.store(), path).ok().map(|blob| blob.len);
    assert_eq!(came(file.keep(&new_text("files/a")).expect("begun")).expect("kept"), ["files/a"]);
    assert_eq!((there("files/a"), session.listed()), (Some(2_500_000), vec!["files/a".to_owned()]));
    let mut kept = Vec::new();
    let (store, blob) = (session.store(), find(&session.store(), "files/a").expect("there"));
    let mut parts = store.blob_reader(&blob).expect("readable");
    while let Some(part) = parts.next_part().expect("readable") {
        kept.extend_from_slice(part);
    }
    assert!(kept == bytes, "every byte");

    for path in ["files/a", "data/a", "files/../a"] {
        assert!(matches!(file.keep(&new_text(path)), Err(NotTaken::Refused(_))), "{path}");
    }
    session.leave_room(Some(Bytes::new(2_499_999)));
    let full = came(file.keep(&new_text("files/b")).expect("begun"));
    assert!(matches!(full, Err(ImportError::Sink(SinkError::Full { .. }))), "{full:?}");
    session.leave_room(None);
    session.hold_work();
    let (stopped, changed) = (file.keep(&new_text("files/b")).expect("begun"), file.keep(&new_text("files/b")).expect("begun"));
    stopped.stop();
    fs::write(&at, "another").expect("written");
    session.run_held();
    assert!(matches!(came(stopped), Err(ImportError::Cancelled)));
    assert!(matches!(came(changed), Err(ImportError::Source(_))));
    assert_eq!(there("files/b"), None);
}

#[test]
fn a_file_is_kept_in_no_other_project_than_it_was_picked_for() {
    let session = Session::new();
    let file = picked(&imports(&session), &written(&session, b"text"));
    session.hold_work();
    let mut running = file.keep(&new_text("files/a")).expect("begun");
    session.open_another();
    session.run_held();
    assert!(matches!(running.poll(), Some(Err(ImportError::Cancelled))));
    assert!(session.listed().is_empty());
}
