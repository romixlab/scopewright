//! The session's sources: the streams of every device under a role.

use crate::Bench;
use sw_api::Scopewright as _;
use sw_session_api::{RecordBlock, Session as _, SourceInfoOwned, SourceKind, Sources as _};

pub(crate) async fn sources(bench: &Bench) -> Vec<SourceInfoOwned> {
    let cx = Bench::agent();
    bench.served.session().sources().list(&cx).await.expect("the sources are listed").into_inner()
}

#[tokio::test(start_paused = true)]
async fn sources_are_the_streams_of_each_role() {
    let bench = Bench::new();
    let listed = sources(&bench).await;
    let seen: Vec<_> = listed
        .iter()
        .map(|s| (s.source.role.0.as_str(), s.source.path.as_str(), s.kind, s.live, s.blocked))
        .collect();
    let expected = [
        ("pw0", "plug.current", SourceKind::Meter, true, None),
        ("pw0", "plug.port", SourceKind::Port, true, None),
        ("pw0", "ticks", SourceKind::Port, true, None),
        ("pw0", "console[0].received", SourceKind::Port, true, None),
        ("pw0", "console[0].level", SourceKind::Port, true, None),
        ("pw0", "console[0].bytes", SourceKind::Port, true, None),
        ("pw0", "console[1].received", SourceKind::Port, true, None),
        ("pw0", "console[1].level", SourceKind::Port, true, None),
        ("pw0", "console[1].bytes", SourceKind::Port, true, None),
        ("pw0", "i2c[0].slave_events", SourceKind::Port, true, Some(RecordBlock::Arguments)),
        ("pw0", "i2c[1].slave_events", SourceKind::Port, true, Some(RecordBlock::Arguments)),
        ("pw0", "uart[0].rx", SourceKind::Port, true, None),
        ("pw0", "uart[0].monitor", SourceKind::Port, true, Some(RecordBlock::Arguments)),
        ("pw0", "uart[1].rx", SourceKind::Port, true, None),
        ("pw0", "uart[1].monitor", SourceKind::Port, true, Some(RecordBlock::Arguments)),
    ];
    assert_eq!(
        seen, expected,
        "the plug, ticks, both consoles, both I2C buses and both UARTs, each stream with why it cannot be recorded"
    );
    assert_eq!(listed[3].name.as_str(), "pw0 console[0].received");

    bench
        .commands
        .mount("pw1", std::sync::Arc::new(sw_fake_device::FakePortwright::new()))
        .expect("pw1 is a role");
    assert_eq!(sources(&bench).await.len(), 2 * expected.len(), "a second device adds its own");

    bench.commands.unmount("pw0");
    let left = sources(&bench).await;
    assert!(left.iter().all(|s| s.source.role.0.as_str() == "pw1"), "a device taken out has no source: {left:?}");
}

#[tokio::test(start_paused = true)]
async fn a_batched_stream_is_a_source_that_records() {
    let bench = Bench::new();
    bench
        .commands
        .mount("nb0", std::sync::Arc::new(sw_fake_device::FakeNumbers::new()))
        .expect("nb0 is a role");
    let listed = sources(&bench).await;
    let seen: Vec<_> = listed
        .iter()
        .filter(|s| s.source.role.0.as_str() == "nb0")
        .map(|s| (s.source.path.as_str(), s.blocked))
        .collect();
    assert_eq!(
        seen,
        [("numbered", None), ("sampled", None), ("burst", None)],
        "the counted and the plain batched stream record as the counted one does; the sink is no source"
    );
}
