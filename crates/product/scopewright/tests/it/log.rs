//! The app's own log: what the app's crates and the libraries log lands in one run under the app's folder.

use logweaver_marks::CallsiteId;
use scopewright::logging::{self, Log};

#[test]
fn marks_tracing_and_log_land_in_one_run_under_the_apps_folder() {
    let root = tempfile::tempdir().expect("a scratch folder");
    logging::install_bridges().expect("nothing else logs in this process");
    // the app's folder does not exist at the first start
    let log = Log::start(Some(root.path().join("scopewright"))).expect("the log starts");
    let path = log.path().expect("a project on disk").to_owned();
    assert_eq!(path, root.path().join("scopewright/logs/scopewright"));
    {
        let _frame = logweaver_marks::span!("app.frame", page: str = "session");
        tracing::info!(name: "from tracing", "a library's event");
        log::warn!("from log");
        log::debug!("too fine for the default filter");
    }
    log.finish().expect("the run closes");

    let run = logweaver_testkit::file::read_file(&path).expect("readable").expect("a run");
    assert!(run.state.is_closed(), "the log closed its run");
    assert_eq!(run.record.producer.id, "scopewright");
    let marks = run.with_dimension(logweaver::tracks::THREAD).count();
    assert!(marks >= 3, "the frame and two events: {marks}");
    let names: Vec<&str> = (1..)
        .map_while(CallsiteId::new)
        .map_while(logweaver_marks::callsite)
        .map(|callsite| callsite.name())
        .collect();
    for name in ["app.frame", "from tracing", "from log"] {
        assert!(names.contains(&name), "{name} is recorded: {names:?}");
    }
    assert!(!names.iter().any(|name| name.contains("too fine")), "info is the default: {names:?}");
}

#[test]
fn without_a_folder_the_log_says_why() {
    let error = Log::start(None).expect_err("no folder");
    assert!(error.to_string().contains("no folder"), "{error}");
}
