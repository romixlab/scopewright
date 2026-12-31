//! An MCAP file from its path to a track for each value (FILE-28).

use crate::Bench;
use crate::reads::{everything, listed};
use crate::sound::path;
use sw_api::Scopewright as _;
use sw_session_api::{FileOpened, FileTimeSource, RunDate, Session as _, Spill, Tapes as _};

/// Two topics: `/bench` with a number and a flag, `/p` with a voltage.
const FILE: &[u8] = include_bytes!("../../../../../fuzz/corpus/mcap/by_hand");

#[tokio::test(start_paused = true)]
async fn an_mcap_file_opens_as_a_track_for_each_value_at_its_time() {
    let bench = Bench::new();
    let file = bench.root.path().join("run.mcap");
    std::fs::write(&file, FILE).expect("written");
    let session = bench.served.session();
    let file = path(file.to_str().expect("text"));
    let reply = session.tapes().open_file(&Bench::person(), file, None, Spill::Ask).await;
    let FileOpened::Items(opened) = reply.expect("opened") else {
        panic!("a file of items")
    };
    let run = bench.read(opened).await.run;
    let dated = crate::onto::listed(&bench, run).await.dated;
    assert_eq!(dated, Some(RunDate::File(FileTimeSource::Mcap)), "the messages say when");
    let tracks = listed(&bench, everything()).await;
    let mut names: Vec<_> = tracks.iter().map(|track| track.name.as_str().to_owned()).collect();
    names.sort();
    let [on, v, x] = names.as_slice() else {
        panic!("three tracks: {names:?}")
    };
    assert!(on.contains("bench.on") && v.contains("bench.v") && x.contains("p.x"), "{names:?}");
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}
