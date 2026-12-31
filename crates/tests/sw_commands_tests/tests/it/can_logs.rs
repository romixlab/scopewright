//! A CAN log from its file to a track for each bus (CAN-8).

use crate::Bench;
use crate::reads::{everything, listed, page, query};
use crate::sound::path;
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TimeRange};
use sw_session_api::{FileOpened, FileTimeSource, RunDate, Session as _, Spill, Tapes as _};
use ww_si::Nanos;

/// Two buses of candump, their first frame at 13:25 on the day the bench's session starts, 2026-12-17.
const LOG: &str = "\
(1797513900.000000) can0 123#112233
(1797513900.000250) can0 7FF#R4
(1797513900.000500) body 18DAF110#021003
";
/// The same first moment on the clock of the session, whose zero is midnight.
const FIRST_AT: i64 = (13 * 3600 + 25 * 60) * 1_000_000_000;

/// Opens `file` and lets it be read; what dates its run.
async fn opened(bench: &Bench, file: &Path) -> Option<RunDate> {
    let text = file.to_str().expect("text");
    let session = bench.served.session();
    let reply = session.tapes().open_file(&Bench::person(), path(text), None, Spill::Ask).await;
    let FileOpened::Items(opened) = reply.expect("opened") else {
        panic!("a file of items")
    };
    let run = bench.read(opened).await.run;
    crate::onto::listed(bench, run).await.dated
}

/// How many items each track holds, and when its first one is, in microseconds from the first of the log.
async fn told(bench: &Bench) -> Vec<(String, usize, i64)> {
    let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
    let mut told = Vec::new();
    for track in listed(bench, everything()).await {
        let page = page(bench, query(track.track, all)).await;
        let first = page.items.first().expect("a track has items");
        told.push((track.name.as_str().to_owned(), page.items.len(), (first.at.raw() - FIRST_AT) / 1_000));
    }
    told.sort();
    told
}

#[tokio::test(start_paused = true)]
async fn a_log_of_candump_opens_as_a_track_for_each_bus() {
    let bench = Bench::new();
    let file = bench.root.path().join("drive.log");
    std::fs::write(&file, LOG).expect("written");
    let dated = opened(&bench, &file).await;
    assert_eq!(dated, Some(RunDate::File(FileTimeSource::CanLog)), "the frames say when");

    let told = told(&bench).await;
    let [body, can0] = told.as_slice() else {
        panic!("a track for each bus: {told:?}")
    };
    assert!(body.0.contains("body") && can0.0.contains("can0"), "{told:?}");
    assert_eq!([(body.1, body.2), (can0.1, can0.2)], [(1, 500), (2, 0)]);
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

#[tokio::test(start_paused = true)]
async fn a_capture_of_can_frames_is_no_capture_of_packets() {
    let bench = Bench::new();
    let file = bench.root.path().join("drive.pcapng");
    std::fs::write(&file, include_bytes!("../../../../../fuzz/corpus/can_log/export_pcapng")).expect("written");
    let dated = opened(&bench, &file).await;
    assert_eq!(dated, Some(RunDate::File(FileTimeSource::CanLog)));
    assert!(listed(&bench, everything()).await.len() >= 2, "a track for each bus");
}
