//! The app closes the file of every open project as it quits (PLAT-8). eframe calls [eframe::App::on_exit] once on
//! every way out of the window, so the tests call it on the app they drew.

use eframe::App as _;
use std::path::Path;

use crate::windows::bench_in_its_window;

/// Whether the project file at `file` was closed: it ends with the tail a close writes after the final index.
pub(crate) fn closed(file: &Path) -> bool {
    let bytes = std::fs::read(file).expect("the project file");
    let tail = bytes.len().checked_sub(ww_tape::TAIL_LEN).expect("longer than a tail");
    ww_tape::Tail::read(&bytes[tail..]).is_ok()
}

#[test]
fn quitting_closes_the_projects_of_every_window() {
    let root = tempfile::tempdir().expect("a scratch folder");
    // held to the end, as a call still on its way holds the commands when the app quits
    let (session, mut h, _bench) = bench_in_its_window(root.path());
    let (bench, empty) = (root.path().join("bench.wwt"), root.path().join("empty.wwt"));
    crate::keep::with_data(&session);
    assert!(!closed(&bench) && !closed(&empty), "open while their windows show them");
    h.state_mut().on_exit();
    assert!(closed(&bench), "the project of the window of its own");
    assert!(closed(&empty), "the project of the main window");
    drop(h);
    assert!(closed(&bench), "and nothing writes to it later");
}
