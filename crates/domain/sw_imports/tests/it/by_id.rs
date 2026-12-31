//! Files read by an importer that a call names (FILE-26).

use crate::host::{ANNE, Session};
use crate::{new_text, read_as, rows, state, trial, two_tables, why};
use eventfull_table_trial::counts_file;
use std::sync::Arc;
use sw_data::import::Importer;
use sw_data_api::{DataError, NewImportOwned, PathError};
use sw_imports::{ImportHost, NewTables, NotBegun, ReadBy, SourceFile, import_recording, import_tables};
use sw_session_api::{JobId, JobStateOwned};

fn by() -> ReadBy {
    ReadBy {
        importer: Importer::in_place(),
        in_use: vec![trial()],
        read_as: read_as(),
    }
}

/// Takes `bytes` in as `new` says.
fn import(session: &Arc<Session>, bytes: &[u8], new: &NewImportOwned) -> Result<JobId, NotBegun> {
    let file = SourceFile::held("run.cnt", bytes.into());
    let new = NewTables::of(&session.store(), file, new).expect("a good path");
    let host: Arc<dyn ImportHost> = session.clone();
    import_tables(&host, ANNE, by(), new)
}

#[test]
fn several_tables_lie_in_a_folder_at_the_path() {
    let session = Session::new();
    import(&session, &two_tables(), &new_text("data/run")).expect("begun");
    assert_eq!(state(&session), JobStateOwned::Done);
    assert_eq!((rows(&session, "data/run/long"), rows(&session, "data/run/short")), (Some(2500), Some(3)));
    assert_eq!(rows(&session, "data/run"), None);
}

#[test]
fn the_only_table_lies_at_the_path_itself() {
    let session = Session::new();
    import(&session, &counts_file(&[("short", &[7, 8, 9])], &[]), &new_text("data/run")).expect("begun");
    assert_eq!((rows(&session, "data/run"), state(&session)), (Some(3), JobStateOwned::Done));

    let again = NewTables::of(&session.store(), SourceFile::held("run.cnt", two_tables().into()), &new_text("data/run"));
    let taken = DataError::Path { why: PathError::Taken };
    assert_eq!(again.map(|_new| ()).expect_err("refused"), taken);
}

#[test]
fn several_tables_take_the_place_of_nothing() {
    let session = Session::new();
    let short = |bytes: &[u16]| counts_file(&[("long", bytes), ("short", bytes)], &[]);
    import(&session, &short(&[1]), &new_text("data/run")).expect("begun");
    session.work().jobs().list().for_each(|job| assert_eq!(job.state, JobStateOwned::Done));
    let over = NewImportOwned { replace: true, ..new_text("data/run") };
    import(&session, &short(&[1, 2]), &over).expect("begun");
    assert_eq!(rows(&session, "data/run/long"), Some(1), "nobody was asked about it");
}

#[test]
fn a_file_without_a_table_says_so() {
    let session = Session::new();
    import(&session, &counts_file(&[], &[]), &new_text("data/run")).expect("begun");
    let state = state(&session);
    // the reader's own words may come from the file: a caller gets the words of the app alone
    assert!(why(&state).contains("did not take the file in"), "{state:?}");
    assert!(session.listed().is_empty());
}

#[test]
fn a_recording_goes_to_the_session_once_it_was_looked_at() {
    let session = Session::new();
    let host: Arc<dyn ImportHost> = session.clone();
    let file = SourceFile::held("run.cnt", two_tables().into());
    let answer = crate::came(import_recording(&host, ANNE, by(), file)).expect("it was looked at");
    assert_eq!(answer.expect_err("a test's session has none"), "this session has no timeline");
}
