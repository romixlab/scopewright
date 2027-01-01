//! An FST and a GHW file from their path to a track for each signal (FILE-40).

use crate::Bench;
use crate::reads::{everything, listed};
use crate::sound::path;
use sw_api::Scopewright as _;
use sw_session_api::{FileOpened, Session as _, Spill, Tapes as _};

/// Opens the file called `name` with these `bytes` and looks for a track for each of `signals`.
async fn opens(name: &str, bytes: &[u8], signals: &[&str]) {
    let bench = Bench::new();
    let file = bench.root.path().join(name);
    std::fs::write(&file, bytes).expect("written");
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
    assert_eq!(names.len(), signals.len(), "{names:?}");
    for signal in signals {
        assert!(names.iter().any(|name| name.contains(signal)), "{signal} of {names:?}");
    }
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

#[tokio::test(start_paused = true)]
async fn an_fst_file_opens_as_a_track_for_each_signal() {
    let signals = ["top.clk", "top.bus", "top.cpu.u", "top.cpu.state", "top.cpu.go", "top.cpu.rst"];
    opens("adder.fst", include_bytes!("../../../../../fuzz/corpus/fst/all"), &signals).await;
}

#[tokio::test(start_paused = true)]
async fn a_ghw_file_opens_as_a_track_for_each_signal() {
    let signals = [
        "top.clk",
        "top.bus",
        "top.cpu.u",
        "top.cpu.state",
        "top.cpu.r.valid",
        "top.cpu.r.data",
        "top.cpu.n",
        "top.cpu.go",
        "top.cpu.g(3).b",
    ];
    opens("adder.ghw", include_bytes!("../../../../../fuzz/corpus/ghw/all"), &signals).await;
}
