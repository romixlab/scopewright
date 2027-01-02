//! The app's own log: what the app's crates and the libraries log lands in one run under the app's folder.

use logweaver_marks::CallsiteId;
use scopewright::logging::{self, Log};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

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

/// A log of an earlier release with another file format.
const OLD_FORMAT: &[u8] = include_bytes!("data/log-eventfull-0.130.wwt");

/// The days a log is kept.
const KEPT_DAYS: u64 = 14;

/// Makes the log project `name` in `logs` of one piece that holds `bytes`, last written `days` ago.
fn old_log(logs: &Path, name: &str, bytes: &[u8], days: u64) -> PathBuf {
    let project = logs.join(name);
    std::fs::create_dir_all(&project).expect("a folder");
    let piece = project.join("00000000-2026-12-23.wwt");
    std::fs::write(&piece, bytes).expect("a piece");
    let file = std::fs::File::options().append(true).open(&piece).expect("its piece");
    let age = Duration::from_secs(days * 86_400);
    file.set_modified(SystemTime::now() - age).expect("its time is set");
    project
}

/// A start and its end under `root`; the name of the project it wrote.
fn one_run(root: &Path) -> String {
    let log = Log::start(Some(root.to_owned())).expect("the log starts");
    let name = log.path().and_then(Path::file_name).expect("a project on disk").to_string_lossy().into_owned();
    log.finish().expect("the run closes");
    name
}

#[test]
fn a_log_of_another_format_goes_whole_once_it_is_older_than_logs_are_kept() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let logs = root.path().join("logs");
    let old = old_log(&logs, "scopewright", OLD_FORMAT, KEPT_DAYS + 1);
    let newer = old_log(&logs, "scopewright_1", OLD_FORMAT, KEPT_DAYS - 1);
    assert_eq!(one_run(root.path()), "scopewright_2");
    assert!(!old.exists(), "past its time");
    assert!(newer.exists(), "within its time");

    // the first name is free again: the start does not come past the other one any more
    old_log(&logs, "scopewright_1", OLD_FORMAT, KEPT_DAYS + 1);
    assert_eq!(one_run(root.path()), "scopewright");
    assert!(!newer.exists(), "past its time by now");
    assert!(logs.join("scopewright_2").exists(), "written just now");
}

#[test]
fn a_damaged_log_stays_however_old_it_is() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let logs = root.path().join("logs");
    let damaged = old_log(&logs, "scopewright_1", b"no project", KEPT_DAYS * 10);
    assert_eq!(one_run(root.path()), "scopewright");
    assert!(damaged.exists(), "beside the run's own");
    let first = tempfile::tempdir().expect("a scratch folder");
    let damaged = old_log(&first.path().join("logs"), "scopewright", b"no project", KEPT_DAYS * 10);
    assert_eq!(one_run(first.path()), "scopewright_1");
    assert!(damaged.exists(), "the one it passed over");
}

#[test]
fn what_the_app_did_not_make_stays_beside_an_old_log() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let logs = root.path().join("logs");
    let with_notes = old_log(&logs, "scopewright", OLD_FORMAT, KEPT_DAYS + 1);
    std::fs::write(with_notes.join("notes.txt"), b"mine").expect("a file of the person");
    let other = old_log(&logs, "scopewright_old", OLD_FORMAT, KEPT_DAYS + 1);
    one_run(root.path());
    assert_eq!(std::fs::read_dir(&with_notes).expect("still there").count(), 2, "the log beside it too");
    assert!(other.exists(), "no name of the app's");
}

#[cfg(unix)]
#[test]
fn no_link_is_followed_to_an_old_log() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().expect("a scratch folder");
    let (logs, elsewhere) = (root.path().join("logs"), root.path().join("elsewhere"));
    let folder = old_log(&elsewhere, "scopewright", OLD_FORMAT, KEPT_DAYS + 1);
    std::fs::create_dir_all(logs.join("scopewright_2")).expect("a folder");
    symlink(&folder, logs.join("scopewright_1")).expect("a link to a folder");
    let piece = folder.join("00000000-2026-12-23.wwt");
    symlink(&piece, logs.join("scopewright_2/00000000-2026-12-23.wwt")).expect("a link to a piece");
    assert_eq!(one_run(root.path()), "scopewright");
    assert_eq!(std::fs::read(&piece).expect("still there"), OLD_FORMAT);
    for link in ["scopewright_1", "scopewright_2/00000000-2026-12-23.wwt"] {
        assert!(logs.join(link).is_symlink(), "{link} stays");
    }
}

/// An earlier release may run beside this one, its log silent for long.
#[cfg(unix)]
#[test]
fn an_old_log_that_a_process_still_writes_stays() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let logs = root.path().join("logs");
    let old = old_log(&logs, "scopewright", OLD_FORMAT, KEPT_DAYS + 1);
    let held = std::fs::File::options().append(true).open(old.join("00000000-2026-12-23.wwt")).expect("its piece");
    held.try_lock().expect("nobody writes it");
    one_run(root.path());
    assert!(old.exists(), "it is written");
    drop(held);
    one_run(root.path());
    assert!(!old.exists(), "free, and past its time");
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
