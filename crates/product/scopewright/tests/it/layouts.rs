//! The window's layouts (PLAT-9) and project (PLAT-8): saved under the app's data folder.

use sw_api::Scopewright as _;
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::{Project as _, ProjectPathOwned, Session as _};
use wire_weaver::CallContext;
use wire_weaver::ww_api::prelude::MaxLen;

use crate::settled::TestSession;

#[test]
fn the_session_saves_layouts_under_the_data_folder() {
    let name = || MaxLen::new("bench".to_owned()).expect("short");
    let in_memory = TestSession::new("roman", [1; 16]);
    let before = futures_lite::future::block_on(in_memory.served().layouts().save(&CallContext::local(), name()));
    assert!(before.is_err(), "a session in memory has no folder: {before:?}");

    let root = tempfile::tempdir().expect("a scratch folder");
    let session =
        TestSession::on_files("roman", [1; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("an untitled project");
    futures_lite::future::block_on(session.served().layouts().save(&CallContext::local(), name())).expect("a new name");
    assert!(root.path().join("layouts/saved/bench.json").exists());
}

#[test]
fn the_session_keeps_its_project_in_ram_until_saved_under_the_data_folder() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session =
        TestSession::on_files("roman", [1; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("an untitled project");
    let untitled = || std::fs::read_dir(root.path().join("untitled")).map_or(0, Iterator::count);
    assert_eq!(untitled(), 0, "a new session lies in RAM, nothing in the untitled folder");
    let file = root.path().join("bench.wwt");
    let path = ProjectPathOwned(MaxLen::new(file.to_str().expect("text").to_owned()).expect("short"));
    futures_lite::future::block_on(session.served().session().project().save_as(&CallContext::local(), path)).expect("saved");
    assert!(file.is_file(), "the project, one file");
    assert!(!root.path().join("bench.files").exists(), "nothing beside it while no stream file is written");
    assert_eq!(untitled(), 0, "nothing in the untitled folder");
}
