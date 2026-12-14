//! The session's store in a project file: opened, sealed, and copied to a new file with its runs.

use sw_capture::{CaptureError, Captures};

/// A run written in a project file is in the copy a transfer makes, and the copy is open to write.
#[test]
fn a_transfer_copies_the_runs_to_a_new_file_and_opens_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let first = Captures::open(&dir.path().join("first.wwt"), 1).expect("a new project file");
    let run = first.begin(7).expect("a run");
    let id = run.id();
    run.close().expect("the run closed");
    first.seal().expect("the piece sealed");
    let to = dir.path().join("copy.wwt");
    let copy = first.transfer(&to, 2).expect("copied");
    assert!(to.exists(), "the copy is a file");
    assert!(copy.store().project().state().runs.contains_key(&id), "the copy holds the run");
    let next = copy.begin(8).expect("the copy takes a new run");
    assert!(next.id() != id, "a new run");
    next.close().expect("closed");
}

/// A transfer is refused onto a file that exists and while a run is written, and leaves no file behind.
#[test]
fn a_transfer_is_refused_onto_a_file_or_while_a_run_is_written() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let taken = dir.path().join("taken.wwt");
    let other = Captures::open(&taken, 1).expect("a project file");
    drop(other);
    let captures = Captures::open(&dir.path().join("first.wwt"), 1).expect("a project file");
    assert!(matches!(captures.transfer(&taken, 2), Err(CaptureError::Store(_))), "a file is there");
    let run = captures.begin(7).expect("a run");
    let to = dir.path().join("copy.wwt");
    assert!(matches!(captures.transfer(&to, 2), Err(CaptureError::Store(_))), "the run is written");
    assert!(!to.exists(), "a refused transfer leaves nothing");
    run.close().expect("closed");
}

/// A store in memory has no file to copy.
#[test]
fn a_store_in_memory_is_not_transferred() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = Captures::in_memory().expect("a store in memory");
    assert!(captures.store().path().is_none(), "no file");
    let to = dir.path().join("copy.wwt");
    assert!(matches!(captures.transfer(&to, 2), Err(CaptureError::Store(_))), "refused");
    assert!(!to.exists(), "nothing written");
}
