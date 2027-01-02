//! A VCD file from its path to its lanes (FILE-38).

use crate::Bench;
use crate::reads::{everything, listed, page, query, span};
use crate::sound::path;
use sw_api::Scopewright as _;
use sw_capture_api::TrackInfoOwned;
use sw_session_api::{FileOpened, OpenedFile, Session as _, Spill, Tapes as _};

/// A clock, a bus, a number, a state and an event in two scopes.
const FILE: &[u8] = include_bytes!("../../../../../fuzz/corpus/vcd/all");

/// [FILE] with times in whole nanoseconds.
pub(crate) fn in_nanoseconds() -> String {
    core::str::from_utf8(FILE).expect("text").replace("100 fs", "100 ns")
}

/// What the app answers that opens a file with these `bytes`.
pub(crate) async fn begun(bench: &Bench, bytes: &[u8]) -> OpenedFile {
    let file = bench.root.path().join("adder.vcd");
    std::fs::write(&file, bytes).expect("written");
    let session = bench.served.session();
    let file = path(file.to_str().expect("text"));
    let reply = session.tapes().open_file(&Bench::person(), file, None, Spill::Ask).await;
    let FileOpened::Items(opened) = reply.expect("opened") else {
        panic!("a file of items")
    };
    opened
}

/// The tracks of the app once it opened a file with these `bytes`.
async fn opened(bench: &Bench, bytes: &[u8]) -> Vec<TrackInfoOwned> {
    let opened = begun(bench, bytes).await;
    let run = bench.read(opened).await.run;
    let dated = crate::onto::listed(bench, run).await.dated;
    assert_eq!(dated, None, "the time of a simulation is that of no day");
    listed(bench, everything()).await
}

#[tokio::test(start_paused = true)]
async fn a_file_in_picoseconds_opens_as_a_track_for_each_signal() {
    let bench = Bench::new();
    let tracks = opened(&bench, FILE).await;
    let names: Vec<_> = tracks.iter().map(|track| track.name.as_str().to_owned()).collect();
    assert_eq!(names.len(), 5, "{names:?}");
    for signal in ["top.clk", "top.bus", "top.cpu.u", "top.cpu.state", "top.cpu.go"] {
        assert!(names.iter().any(|name| name.contains(signal)), "{signal} of {names:?}");
    }
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

#[tokio::test(start_paused = true)]
async fn a_file_in_nanoseconds_opens_as_one_bank_beside_its_numbers_texts_and_events() {
    let bench = Bench::new();
    let tracks = opened(&bench, in_nanoseconds().as_bytes()).await;
    let names: Vec<_> = tracks.iter().map(|track| track.name.as_str().to_owned()).collect();
    assert_eq!(names.len(), 4, "{names:?}");
    let bank = tracks
        .iter()
        .find(|track| !track.name.as_str().contains("top."))
        .expect("the bank goes by the file");
    assert!(bank.name.as_str().contains("adder.vcd"), "{names:?}");
    // an agent reads each change with the name of its signal and its value
    let read = page(&bench, query(bank.track, span(-1_000, 3_600_000))).await;
    let lines: Vec<_> = read.items.iter().map(|item| item.line.as_str()).collect();
    for line in ["top.clk=0", "top.clk=1", "top.bus[8:0]=XXXXXXXXX", "top.bus[8:0]=01ZXLHWU-"] {
        assert!(lines.contains(&line), "{line} of {lines:?}");
    }
    assert_eq!(lines.len(), 6, "{lines:?}");
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}
