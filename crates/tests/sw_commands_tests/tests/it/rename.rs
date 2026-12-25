//! `session.project.rename` (PLAT-8): an untitled project takes the name, a saved one is renamed on disk, and what
//! cannot be named is refused with why.

use crate::Bench;
use crate::project::at;
use crate::session::{cycle, name, refused};
use sw_api::Scopewright as _;
use sw_session_api::{Project as _, Session as _, SessionError};

#[tokio::test(start_paused = true)]
async fn an_untitled_project_takes_the_name_and_its_save_suggests_it() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    session.project().rename(&cx, name("bench")).await.expect("renamed");
    let listed = session.list(&cx).await.expect("readable").into_inner();
    assert_eq!(listed[0].name.as_str(), "bench");
    assert!(listed[0].path.is_none(), "still untitled");
    let suggested = session.project().suggest_path(&cx).await.expect("a path");
    assert!(suggested.0.as_str().ends_with("/projects/bench.wwt"), "{}", suggested.0.as_str());
}

#[tokio::test(start_paused = true)]
async fn a_saved_project_is_renamed_on_disk() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    cycle(&bench).await;
    let old = bench.root.path().join("projects").join("old.wwt");
    session.project().save_as(&cx, at(&old)).await.expect("saved");
    session.project().rename(&cx, name("fresh")).await.expect("renamed");
    let fresh = bench.root.path().join("projects").join("fresh.wwt");
    assert!(fresh.exists() && !old.exists(), "the file took the name");
    let listed = session.list(&cx).await.expect("readable").into_inner();
    assert_eq!(listed[0].name.as_str(), "fresh");
    assert_eq!(listed[0].path.as_ref().map(|p| p.0.as_str()), fresh.to_str());
}

#[tokio::test(start_paused = true)]
async fn a_taken_or_bad_name_is_refused_and_nothing_moves() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    cycle(&bench).await;
    let folder = bench.root.path().join("projects");
    let old = folder.join("old.wwt");
    session.project().save_as(&cx, at(&old)).await.expect("saved");
    std::fs::create_dir_all(folder.join("taken.wwt")).expect("another project");
    let reply = session.project().rename(&cx, name("taken")).await;
    assert_eq!(refused(reply), Some(SessionError::Exists));
    assert!(old.exists(), "the project stays");
    for bad in ["", "  ", ".hidden", "a/b"] {
        assert!(session.project().rename(&cx, name(bad)).await.is_err(), "{bad:?} is refused");
    }
    assert!(old.exists());
}
