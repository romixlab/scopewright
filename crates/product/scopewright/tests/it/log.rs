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

/// A run keeps its log when an earlier project cannot be read, and the window names the folder and the reason.
#[test]
fn a_log_project_that_cannot_be_read_is_told_and_the_run_logs_beside_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let logs = root.path().join("logs");
    std::fs::create_dir(&logs).expect("a folder");
    let unread = logs.join("scopewright");
    std::fs::write(&unread, b"no project").expect("a file in its place");
    let log = Log::start(Some(root.path().to_owned())).expect("the log starts");
    assert_eq!(log.path(), Some(logs.join("scopewright_1").as_path()));
    let notices = log.notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    let notice = notices.first().expect("one notice");
    assert!(notice.contains(unread.to_str().expect("a path in UTF-8")), "the folder: {notice}");
    assert!(!notice.ends_with(": "), "the reason: {notice}");
    log.finish().expect("the run closes");
    assert_eq!(std::fs::read(&unread).expect("still there"), b"no project");
}

#[test]
fn a_refused_folder_is_named_with_its_cause_first() {
    let path = std::path::PathBuf::from("logs/scopewright");
    let error = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let store = eventfull_store::StoreError::Io { what: "open", path, error };
    let cause = store.to_string();
    let told = logging::LogError::Start(logweaver::StartError::Store(store)).to_string();
    assert_eq!(told, cause);
    assert!(told.contains("logs/scopewright"), "{told}");
}
