//! Similar sessions (PLAT-8): the same device and file tracks, the Who tracks aside.

use crate::Bench;
use crate::record::{of_pw0, record};
use crate::session::{cycle, name};
use sw_api::Scopewright as _;
use sw_api_types::SessionId;
use sw_capture_api::Capture as _;
use sw_commands::SESSION;
use sw_session_api::Session as _;

/// The sessions similar to the person's.
async fn similar(bench: &Bench) -> Vec<SessionId> {
    bench.served.session().similar(&Bench::person()).await.expect("readable").into_inner()
}

/// The person records pw0's UART receiver in their session and stops.
async fn uart(bench: &Bench) {
    record(bench, of_pw0(&["uart[0].rx"])).await.expect("the port's rx records");
    bench.served.capture().stop(&Bench::person(), None).await.expect("a recording runs");
}

#[tokio::test(start_paused = true)]
async fn a_session_of_the_same_device_tracks_is_similar_and_one_of_acts_only_is_not() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    uart(&bench).await;
    assert!(similar(&bench).await.is_empty(), "the only session");

    let b = session.new(&cx, name("bench B")).await.expect("room for one more");
    cycle(&bench).await;
    assert!(similar(&bench).await.is_empty(), "an act is a Who track: B holds no device track");
    uart(&bench).await;
    assert_eq!(similar(&bench).await, [SESSION], "B records the same port");

    let c = session.new(&cx, name("bench C")).await.expect("room for one more");
    uart(&bench).await;
    record(&bench, of_pw0(&["console[0].received"])).await.expect("the console records");
    assert!(!similar(&bench).await.contains(&SESSION), "C records one stream more");
    session.attach(&cx, SESSION).await.expect("an open session");
    assert_eq!(similar(&bench).await, [b], "C is not like A");
    assert_ne!(c, b);
}
