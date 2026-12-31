//! A VCD file from its path to a track for each signal (FILE-38).

use crate::Bench;
use crate::reads::{everything, listed};
use crate::sound::path;
use sw_api::Scopewright as _;
use sw_session_api::{FileOpened, Session as _, Spill, Tapes as _};

/// A clock, a bus, a number, a state and an event in two scopes.
const FILE: &[u8] = include_bytes!("../../../../../fuzz/corpus/vcd/all");

#[tokio::test(start_paused = true)]
async fn a_vcd_file_opens_as_a_track_for_each_signal() {
    let bench = Bench::new();
    let file = bench.root.path().join("adder.vcd");
    std::fs::write(&file, FILE).expect("written");
    let session = bench.served.session();
    let file = path(file.to_str().expect("text"));
    let reply = session.tapes().open_file(&Bench::person(), file, None, Spill::Ask).await;
    let FileOpened::Items(opened) = reply.expect("opened") else {
        panic!("a file of items")
    };
    let run = bench.read(opened).await.run;
    let dated = crate::onto::listed(&bench, run).await.dated;
    assert_eq!(dated, None, "the time of a simulation is that of no day");
    let tracks = listed(&bench, everything()).await;
    let names: Vec<_> = tracks.iter().map(|track| track.name.as_str().to_owned()).collect();
    assert_eq!(names.len(), 5, "{names:?}");
    for signal in ["top.clk", "top.bus", "top.cpu.u", "top.cpu.state", "top.cpu.go"] {
        assert!(names.iter().any(|name| name.contains(signal)), "{signal} of {names:?}");
    }
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}
