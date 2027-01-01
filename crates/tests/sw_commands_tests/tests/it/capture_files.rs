//! Captures of other logic analyzers from their path to tracks (FILE-39).

use crate::Bench;
use crate::reads::{everything, listed};
use crate::sound::path;
use sw_api::Scopewright as _;
use sw_session_api::{FileOpened, Session as _, SessionError, Spill, Tapes as _};
use wire_weaver::call::CallError;

/// Two digital channels and an analog one, 5 samples each.
const FILE: &[u8] = include_bytes!("../../../../../fuzz/corpus/captures/session");

#[tokio::test(start_paused = true)]
async fn a_capture_of_sigrok_opens_as_a_lane_and_a_curve() {
    let bench = Bench::new();
    let file = bench.root.path().join("i2c.sr");
    std::fs::write(&file, FILE).expect("written");
    let session = bench.served.session();
    let file = path(file.to_str().expect("text"));
    let reply = session.tapes().open_file(&Bench::person(), file, None, Spill::Ask).await;
    let FileOpened::Items(opened) = reply.expect("opened") else {
        panic!("a file of items")
    };
    let run = bench.read(opened).await.run;
    assert_eq!(crate::onto::listed(&bench, run).await.dated, None, "the file has no date");
    let tracks = listed(&bench, everything()).await;
    let names: Vec<_> = tracks.iter().map(|track| track.name.as_str().to_owned()).collect();
    for name in ["logic:1,3", "VCC"] {
        assert!(names.iter().any(|track| track.contains(name)), "{name} of {names:?}");
    }
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

/// A `.sal` file and the exports end as other files do, so only the importer takes them.
#[tokio::test(start_paused = true)]
async fn a_file_of_logic_2_is_not_opened_by_its_path() {
    let bench = Bench::new();
    let file = bench.root.path().join("Session 0.sal");
    std::fs::write(&file, b"PK").expect("written");
    let file = path(file.to_str().expect("text"));
    let reply = bench.served.session().tapes().open_file(&Bench::person(), file, None, Spill::Ask).await;
    assert!(matches!(reply, Err(CallError::Api(SessionError::NotOpenable))), "{reply:?}");
}
