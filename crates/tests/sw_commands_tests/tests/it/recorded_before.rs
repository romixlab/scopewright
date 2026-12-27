//! A project recorded by the version before opens in this one, and its device streams read as they did (DEV-1).

use crate::project::at;
use crate::reads::{everything, listed, page, query, span};
use crate::record::{of_pw0, record, recorded};
use crate::{Bench, WALL_ZERO};
use std::path::Path;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture_api::Capture as _;
use sw_session_api::{Project as _, Session as _};
use ww_si::Timed;
use ww_si::origins::DeviceMicros;
use ww_uart::Second;

/// The streams of the recording.
const STREAMS: [&str; 4] = ["console[0].received", "console[0].level", "console[1].bytes", "uart[0].rx"];

/// What each track of a recording shows: its path, then each item's start in nanoseconds and its line.
type Shown = Vec<(String, Vec<(i64, String)>)>;

/// Records each of [STREAMS]. `tests/fixtures/project-0.37.wwt` was written by this, built on wire_weaver 0.20.1.
async fn records(bench: &Bench) {
    let tape = record(bench, of_pw0(&STREAMS)).await.expect("a tape");
    recorded(bench, tape, 0).await;
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(5)).await;
    let consoles = bench.device.consoles();
    consoles[0].receive("boot");
    consoles[0].change(Timed::new(DeviceMicros::from_raw(7_u32), true));
    consoles[1].receive_bytes(Second::micro(10_u32), b"hi");
    let uart = &bench.device.uarts()[0];
    uart.receive(Second::micro(100_000_u32), b"ab");
    recorded(bench, tape, 5).await;
    tokio::time::advance(Duration::from_millis(5)).await;
    uart.lose(3);
    uart.receive(Second::micro(105_000_u32), b"cd");
    recorded(bench, tape, 6).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
}

/// What the recording of `bench` shows, and how many gaps it has. The person reads the types from the project alone.
async fn shown(bench: &Bench) -> (Shown, usize) {
    let mut shown = Vec::new();
    let mut lost = 0;
    let all = span(-1_000_000_000_000, 1_000_000_000_000);
    for info in listed(bench, everything()).await {
        let Some(source) = info.source else { continue };
        let read = page(bench, query(info.track, all)).await;
        let first = read.items.first().map_or(0, |item| item.at.raw());
        let line = |item: &sw_capture_api::ItemViewOwned| (item.at.raw() - first, item.line.to_string());
        shown.push((source.path.to_string(), read.items.iter().map(line).collect()));
    }
    let captures = bench.commands.captures_of(bench.commands.focused()).expect("open");
    let store = captures.store();
    let runs = store.snapshot().expect("the store is readable");
    // a saved recording is a closed run
    for id in runs.runs.keys().chain(&runs.closed) {
        let described = store.described(*id).expect("its definitions are readable");
        lost += described.tracks.values().map(|def| store.gaps(*id, track_def_id(def)).len()).sum::<usize>();
    }
    shown.sort();
    (shown, lost)
}

/// The project `file`, opened in a session of its own without the device.
async fn opened(file: &Path) -> Bench {
    let bench = Bench::on_files_at([2; 16], WALL_ZERO);
    bench.served.session().open(&Bench::person(), at(file)).await.expect("opened");
    bench.agent_to_front().await;
    bench.commands.unmount("pw0");
    bench
}

#[tokio::test(start_paused = true)]
async fn a_project_of_the_version_before_reads_as_one_recorded_now() {
    let now = Bench::on_files_at([1; 16], WALL_ZERO);
    records(&now).await;
    let (told, lost) = shown(&now).await;
    assert_eq!((told.len(), lost), (STREAMS.len(), 1), "{told:?}");
    let dir = tempfile::tempdir().expect("a scratch folder");
    let saved = dir.path().join("now.wwt");
    now.served.session().project().save_as(&Bench::person(), at(&saved)).await.expect("saved");
    drop(now);
    let again = opened(&saved).await;
    let (told, lost) = shown(&again).await;
    assert_eq!(lost, 1, "the lost bytes stay known after a save");
    drop(again);

    let file = dir.path().join("0.37.wwt");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project-0.37.wwt"), &file).expect("copied");
    let bench = opened(&file).await;
    assert_eq!(shown(&bench).await, (told, lost), "without the device");
}
